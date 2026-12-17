export type InstallPhase = "idle" | "downloading" | "verifying" | "done" | "failed" | "cancelled";

/** Evento `model-install-progress` do backend (download da IA e da voz na primeira abertura). */
export interface InstallProgress {
  phase: InstallPhase;
  current_file: string;
  downloaded_bytes: number;
  total_bytes: number;
  bytes_per_sec: number;
  error: string | null;
}

export interface ModelInstallStatus {
  /** LLM e voz instalados. */
  installed: boolean;
  llm_installed: boolean;
  stt_installed: boolean;
  /** Bytes que ainda faltam baixar. */
  size_bytes: number;
  /** Modelos que faltam (ex.: "Qwen2.5-1.5B-Instruct", "NVIDIA Parakeet TDT 0.6B v3"). */
  models: string[];
  progress: InstallProgress | null;
}

const MB = 1024 * 1024;
const GB = 1024 * MB;

const fmt = (n: number, digits: number) =>
  n.toLocaleString("pt-BR", { minimumFractionDigits: digits, maximumFractionDigits: digits });

export function formatSize(bytes: number): string {
  return bytes >= GB ? `${fmt(bytes / GB, 1)} GB` : `${fmt(bytes / MB, 0)} MB`;
}

export function installPercent(p: InstallProgress): number {
  if (p.phase === "verifying" || p.phase === "done") return 100;
  if (!p.total_bytes) return 0;
  return Math.min(100, Math.floor((p.downloaded_bytes / p.total_bytes) * 100));
}

/** "412 MB de 1.066 MB · 12,3 MB/s · falta ~1 min" */
export function installDetail(p: InstallProgress): string {
  const done = `${fmt(p.downloaded_bytes / MB, 0)} MB de ${fmt(p.total_bytes / MB, 0)} MB`;
  if (p.bytes_per_sec <= 0) return done;
  const speed = `${fmt(p.bytes_per_sec / MB, 1)} MB/s`;
  const secs = Math.max(0, (p.total_bytes - p.downloaded_bytes) / p.bytes_per_sec);
  const eta = secs < 60 ? `~${Math.max(1, Math.round(secs))} s` : `~${Math.round(secs / 60)} min`;
  return `${done} · ${speed} · falta ${eta}`;
}
