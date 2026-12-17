import React, { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Download, RotateCcw, X } from "lucide-react";
import {
  formatSize,
  installDetail,
  installPercent,
  type InstallProgress,
  type ModelInstallStatus,
} from "../utils/modelInstall";

export interface ModelInstall {
  status: ModelInstallStatus | null;
  progress: InstallProgress | null;
  /** O modelo ainda não está no disco (a conversa livre não funciona até baixar). */
  needsModel: boolean;
  start: () => void;
  cancel: () => void;
}

/** Estado do download do modelo de IA: pergunta ao backend ao abrir e acompanha o progresso. */
export function useModelInstall(): ModelInstall {
  const [status, setStatus] = useState<ModelInstallStatus | null>(null);
  const [progress, setProgress] = useState<InstallProgress | null>(null);

  useEffect(() => {
    let alive = true;
    invoke<ModelInstallStatus>("get_model_install_status")
      .then((s) => {
        if (!alive || !s) return;
        setStatus(s);
        if (s.progress) setProgress(s.progress);
      })
      .catch(() => {});
    const unlisten = listen<InstallProgress>("model-install-progress", (ev) => {
      setProgress(ev.payload);
      if (ev.payload.phase === "done") setStatus((s) => (s ? { ...s, installed: true } : s));
    });
    return () => {
      alive = false;
      unlisten.then((u) => u()).catch(() => {});
    };
  }, []);

  const start = () => {
    setProgress((p) => ({
      phase: "downloading",
      current_file: p?.current_file ?? "",
      downloaded_bytes: p?.downloaded_bytes ?? 0,
      total_bytes: p?.total_bytes || status?.size_bytes || 0,
      bytes_per_sec: 0,
      error: null,
    }));
    invoke("install_model").catch(() => {});
  };
  const cancel = () => {
    invoke("cancel_model_install").catch(() => {});
  };

  const needsModel = status?.installed === false && progress?.phase !== "done";
  return { status, progress, needsModel, start, cancel };
}

/** Selo curto para o avatar enquanto baixa ("IA 34%"). */
export function installBadge(install: ModelInstall): string | undefined {
  const p = install.progress;
  if (!install.needsModel || !p) return undefined;
  if (p.phase === "downloading") return `IA ${installPercent(p)}%`;
  if (p.phase === "verifying") return "IA ✓…";
  return undefined;
}

/** Cartão do download do modelo: progresso, erro com "tentar de novo" ou o botão para baixar. */
export const ModelSetupCard: React.FC<{ install: ModelInstall }> = ({ install }) => {
  const { status, progress, needsModel, start, cancel } = install;
  if (!needsModel) return null;
  const phase = progress?.phase ?? "idle";

  if (phase === "downloading" || phase === "verifying") {
    const pct = installPercent(progress!);
    return (
      <section className="model-setup" aria-label="Instalação da IA local" data-testid="model-setup">
        <div className="model-setup-head">
          <strong>{phase === "verifying" ? "Conferindo os arquivos…" : `Baixando a IA local · ${pct}%`}</strong>
          {phase === "downloading" && (
            <button type="button" className="model-setup-icon" aria-label="Cancelar download" onClick={cancel}>
              <X size={11} aria-hidden="true" />
            </button>
          )}
        </div>
        <div
          className={`model-setup-bar ${phase === "verifying" ? "busy" : ""}`}
          role="progressbar"
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={pct}
        >
          <span style={{ width: `${pct}%` }} />
        </div>
        {phase === "downloading" && <small>{installDetail(progress!)}</small>}
      </section>
    );
  }

  const size = status?.size_bytes ? ` (${formatSize(status.size_bytes)})` : "";
  // Quem já tinha a IA de conversa só precisa do modelo de voz novo.
  const onlyVoice = status?.llm_installed === true && status.stt_installed === false;
  return (
    <section className="model-setup" aria-label="Instalação da IA local" data-testid="model-setup">
      {phase === "failed" ? (
        <>
          <strong>Não deu para baixar a IA</strong>
          {progress?.error && <small className="model-setup-error">{progress.error}</small>}
          <button type="button" className="model-setup-action" onClick={start}>
            <RotateCcw size={11} aria-hidden="true" /> Tentar de novo
          </button>
        </>
      ) : (
        <>
          <strong>{onlyVoice ? "O reconhecimento de voz ainda não está instalado" : "A IA local ainda não está instalada"}</strong>
          <small>
            {onlyVoice
              ? "Ele entende o que você fala sem internet, depois de baixado uma única vez."
              : "IA de conversa e reconhecimento de voz rodam no seu computador, sem internet, depois de baixados uma única vez."}
          </small>
          <button type="button" className="model-setup-action" onClick={start}>
            <Download size={11} aria-hidden="true" /> Baixar{size}
          </button>
        </>
      )}
    </section>
  );
};
