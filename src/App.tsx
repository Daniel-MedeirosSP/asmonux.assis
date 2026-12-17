import React, { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { save } from "@tauri-apps/plugin-dialog";
import {
  Activity,
  FileText,
  Globe,
  Minimize2,
  Mic,
  MicOff,
  Pin,
  Send,
  Volume2,
  VolumeX,
} from "lucide-react";
import { AVATAR_CATALOG } from "./avatars/catalog";
import { AvatarStage } from "./components/AvatarStage";
import { FloatingAvatar } from "./components/FloatingAvatar";
import { LlmPowerSwitch } from "./components/LlmPowerSwitch";
import { LogsDrawer } from "./components/LogsDrawer";
import { installBadge, ModelSetupCard, useModelInstall } from "./components/ModelSetup";
import { MermaidPanel } from "./components/MermaidPanel";
import { QuickBox, type QuickAction } from "./components/QuickBox";
import { SearchEngineModal } from "./components/SearchEngineModal";
import { AVATAR_MOODS } from "./types";
import type {
  Activity as DailyActivity,
  AssistantReply,
  AvatarMood,
  ChatMessageItem,
  LlmPowerMode,
  LlmStatusSnapshot,
  LogsSnapshot,
  SmartarConfig,
  TelemetrySnapshot,
} from "./types";
import { encodeMonoWav16k } from "./utils/audioWav";
import { activityAt } from "./utils/dailyRoutine";
import {
  formatCpu,
  formatMemory,
  formatOpenApps,
  quickResultText,
  type QuickResult,
} from "./utils/quickStats";
import {
  applyWindowMode,
  captureAnchor,
  closeAssistant,
  WINDOW_SIZES,
  type WidgetMode,
} from "./utils/widgetWindow";

let messageSeq = 0;
const nextId = (prefix: string) => `${prefix}-${++messageSeq}`;

const DEFAULT_LLM_STATUS: LlmStatusSnapshot = {
  power_mode: "auto",
  runtime_state: "sleeping",
  model_name: "Qwen2.5-1.5B-Instruct-Q4_K_M.gguf",
  model_size_mb: 0,
  estimated_ram_mb: 0,
  last_boot_ms: null,
  model_exists: false,
};

export const App: React.FC = () => {
  const [config, setConfig] = useState<SmartarConfig>({
    selected_avatar: "smartbot",
    llm_power_mode: "auto",
    always_on_top: true,
    browser_bridge_port: 47891,
    browser_bridge_token: "",
  });
  const [llmStatus, setLlmStatus] = useState<LlmStatusSnapshot>(DEFAULT_LLM_STATUS);
  const [mood, setMood] = useState<AvatarMood>("smile");
  const [messages, setMessages] = useState<ChatMessageItem[]>([
    {
      id: "welcome",
      role: "assistant",
      text: "Olá! Sou o Smartar. Posso abrir apps, interagir com Office/Terminal/Navegador, gerar gráficos Mermaid e conversar offline em < 5s.",
      mood: "smile",
    },
  ]);
  const [input, setInput] = useState("");
  const [busy, setBusy] = useState(false);
  const [widgetMode, setWidgetMode] = useState<WidgetMode>("avatar");
  const modelInstall = useModelInstall();
  // Avatar perto da borda de baixo: a caixa rápida abre acima dele.
  const [quickAbove, setQuickAbove] = useState(false);
  const [quickReply, setQuickReply] = useState<QuickResult | string | null>(null);
  const [quickActive, setQuickActive] = useState<QuickAction | null>(null);
  // Rotina do horário (café, almoço, jantar, água); conferida a cada 30 s.
  const [activity, setActivity] = useState<DailyActivity | null>(() => activityAt(new Date()));
  const [activeTab, setActiveTab] = useState<"chat" | "avatars" | "logs">("chat");
  const [autoSpeak, setAutoSpeak] = useState(false);
  const [recording, setRecording] = useState(false);
  const [pendingSearchQuery, setPendingSearchQuery] = useState<string | null>(null);
  const [pendingTerminalCmd, setPendingTerminalCmd] = useState<string | null>(null);
  const [logsSnapshot, setLogsSnapshot] = useState<LogsSnapshot | null>(null);
  const [lastLatencyMs, setLastLatencyMs] = useState<number | null>(null);

  const audioCtxRef = useRef<AudioContext | null>(null);
  const speakTimerRef = useRef<number | null>(null);
  const streamRef = useRef<MediaStream | null>(null);
  const pcmChunksRef = useRef<Float32Array[]>([]);
  const quickStackRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    // Abre só com o avatar, no canto inferior direito da tela.
    applyWindowMode("avatar", { dock: true });
    invoke<SmartarConfig>("get_config").then(setConfig).catch(() => {});
    invoke<LlmStatusSnapshot>("get_llm_status").then(setLlmStatus).catch(() => {});

    const unlistenPromise = listen<LlmStatusSnapshot>("llm-status-changed", (ev) => {
      setLlmStatus(ev.payload);
    });
    return () => {
      unlistenPromise.then((u) => u()).catch(() => {});
      if (speakTimerRef.current !== null) window.clearTimeout(speakTimerRef.current);
    };
  }, []);

  useEffect(() => {
    document.documentElement.dataset.widgetMode = widgetMode;
  }, [widgetMode]);

  useEffect(() => {
    const timer = window.setInterval(() => setActivity(activityAt(new Date())), 30_000);
    return () => window.clearInterval(timer);
  }, []);

  // A janela acompanha a altura da caixa rápida (cresce com a resposta).
  useEffect(() => {
    if (widgetMode !== "quick") return;
    const el = quickStackRef.current;
    if (!el) return;
    const fit = () =>
      applyWindowMode("quick", {
        size: {
          width: WINDOW_SIZES.quick.width,
          height: Math.ceil(el.getBoundingClientRect().height) || WINDOW_SIZES.quick.height,
        },
      });
    fit();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(fit);
    observer.observe(el);
    return () => observer.disconnect();
  }, [widgetMode]);

  const switchWidgetMode = (mode: WidgetMode) => {
    setWidgetMode(mode);
    // "quick" é dimensionado pelo efeito acima, conforme o conteúdo.
    if (mode !== "quick") applyWindowMode(mode);
  };

  const openQuickBox = async () => {
    const anchor = await captureAnchor();
    setQuickAbove(anchor.bottom);
    setQuickReply(null);
    setQuickActive(null);
    switchWidgetMode("quick");
  };

  const pushAssistant = (prefix: string, text: string, replyMood: AvatarMood) => {
    setMessages((prev) => [...prev, { id: nextId(prefix), role: "assistant", text, mood: replyMood }]);
  };

  const handleQuickAction = async (action: QuickAction) => {
    if (busy) return;
    // Segundo clique no filtro já aberto fecha o resultado (alterna).
    if (quickActive === action) {
      setQuickActive(null);
      setQuickReply(null);
      return;
    }
    setBusy(true);
    setQuickActive(action);
    setMood("thinking");
    try {
      const result =
        action === "ar"
          ? formatOpenApps(await invoke<string[]>("list_running_apps"))
          : (action === "mem" ? formatMemory : formatCpu)(
              await invoke<TelemetrySnapshot>("get_telemetry")
            );
      setQuickReply(result);
      setMood("smile");
      const text = quickResultText(result);
      pushAssistant(action, text, "smile");
      // Botões não passam pelo send_message: registra a ação no log do dia por aqui.
      invoke("log_quick_action", { action, prompt: `botão ${action}`, result: text }).catch(() => {});
    } catch (err) {
      const text = String(err);
      setQuickReply(text);
      setMood("cry");
      pushAssistant(`${action}e`, text, "cry");
    } finally {
      setBusy(false);
    }
  };

  const handleQuickSubmit = async () => {
    const reply = await sendText();
    if (reply === null) return;
    setQuickActive(null);
    setQuickReply(reply.text);
    // Busca, terminal e diagramas precisam de confirmação/espaço: segue no painel completo.
    if (reply.prompt_search_engines || reply.pending_terminal_command || reply.mermaid) {
      switchWidgetMode("panel");
    }
  };

  const refreshLogs = async () => {
    try {
      const snap = await invoke<LogsSnapshot>("get_logs_snapshot");
      setLogsSnapshot(snap);
    } catch {
      // Ignored in browser-only test preview
    }
  };

  const handlePowerModeChange = async (mode: LlmPowerMode) => {
    try {
      const next = await invoke<LlmStatusSnapshot>("set_llm_power_mode", { mode });
      setLlmStatus(next);
    } catch (err) {
      setMessages((prev) => [
        ...prev,
        { id: nextId("err"), role: "assistant", text: String(err), mood: "cry" },
      ]);
      setMood("cry");
    }
  };

  const handleSelectAvatar = async (avatarId: string) => {
    setConfig((prev) => ({ ...prev, selected_avatar: avatarId }));
    try {
      await invoke("set_selected_avatar", { avatarId });
    } catch {
      // Safe fallback in isolated UI tests
    }
  };

  const toggleAlwaysOnTop = async () => {
    const next = !config.always_on_top;
    setConfig((prev) => ({ ...prev, always_on_top: next }));
    try {
      await invoke("set_always_on_top", { enabled: next });
    } catch {
      // Ignore outside Tauri
    }
  };

  const sendText = async (
    overrideText?: string
  ): Promise<Pick<AssistantReply, "text" | "prompt_search_engines" | "pending_terminal_command" | "mermaid"> | null> => {
    const textToSend = (overrideText ?? input).trim();
    if (!textToSend || busy) return null;

    if (!overrideText) setInput("");
    setMessages((prev) => [
      ...prev,
      { id: nextId("u"), role: "user", text: textToSend },
    ]);
    setBusy(true);
    setMood("thinking");

    try {
      const reply = await invoke<AssistantReply>("send_message", { message: textToSend });
      setMood(reply.mood);
      setLlmStatus(reply.llm_status);
      setLastLatencyMs(reply.latency_ms);

      if (reply.prompt_search_engines) {
        setPendingSearchQuery(reply.prompt_search_engines);
      }
      if (reply.pending_terminal_command) {
        setPendingTerminalCmd(reply.pending_terminal_command);
      }

      setMessages((prev) => [
        ...prev,
        {
          id: nextId("a"),
          role: "assistant",
          text: reply.text,
          latencyMs: reply.latency_ms,
          mood: reply.mood,
          mermaid: reply.mermaid,
        },
      ]);

      if (autoSpeak && reply.text) {
        setMood("speaking");
        if (speakTimerRef.current !== null) window.clearTimeout(speakTimerRef.current);
        // tts_speak só dispara o processo de voz; estima a duração (~14 caracteres/s) para voltar ao humor.
        const speakMs = Math.min(30_000, Math.max(1_500, reply.text.length * 70));
        speakTimerRef.current = window.setTimeout(() => {
          speakTimerRef.current = null;
          setMood(reply.mood);
        }, speakMs);
        invoke("tts_speak", { text: reply.text }).catch(() => setMood(reply.mood));
      }
      return reply;
    } catch (err) {
      const text = `Erro: ${err}`;
      setMood("migraine");
      setMessages((prev) => [
        ...prev,
        { id: nextId("e"), role: "assistant", text, mood: "migraine" },
      ]);
      return { text, prompt_search_engines: null, pending_terminal_command: null, mermaid: null };
    } finally {
      setBusy(false);
    }
  };

  const handleConfirmSearch = async (engines: string[]) => {
    if (!pendingSearchQuery) return;
    const query = pendingSearchQuery;
    setPendingSearchQuery(null);
    try {
      const urls = await invoke<string[]>("execute_web_search", { query, engines });
      setMood("smile");
      setMessages((prev) => [
        ...prev,
        {
          id: nextId("s"),
          role: "assistant",
          text: `Pesquisa aberta no navegador padrão (${engines.join(", ")}):\n${urls.join("\n")}`,
          mood: "smile",
        },
      ]);
    } catch (err) {
      setMood("angry");
      setMessages((prev) => [
        ...prev,
        { id: nextId("se"), role: "assistant", text: String(err), mood: "angry" },
      ]);
    }
  };

  const handleConfirmTerminal = async () => {
    if (!pendingTerminalCmd) return;
    const cmd = pendingTerminalCmd;
    setPendingTerminalCmd(null);
    try {
      const res = await invoke<{ exit_code: number; stdout: string; stderr: string; latency_ms: number }>(
        "run_confirmed_terminal",
        { command: cmd, preferredShell: null }
      );
      setMood("smile");
      setMessages((prev) => [
        ...prev,
        {
          id: nextId("t"),
          role: "assistant",
          text: `Terminal (exit ${res.exit_code}, ${res.latency_ms} ms):\n${res.stdout || res.stderr || "(sem saída)"}`,
          latencyMs: res.latency_ms,
          mood: "smile",
        },
      ]);
    } catch (err) {
      setMood("cry");
      setMessages((prev) => [
        ...prev,
        { id: nextId("te"), role: "assistant", text: String(err), mood: "cry" },
      ]);
    }
  };

  const handleExportMermaid = async (
    mermaidCode: string,
    format: "mmd" | "md" | "svg" | "png",
    svgContent?: string
  ) => {
    try {
      const chosen = await save({
        defaultPath: `smartar-diagram.${format}`,
        filters: [{ name: format.toUpperCase(), extensions: [format] }],
      });
      if (!chosen) return;
      const savedPath = await invoke<string>("export_mermaid", {
        targetPath: chosen,
        format,
        mermaidCode,
        renderedPayload: svgContent ?? null,
      });
      setMood("smile");
      setMessages((prev) => [
        ...prev,
        {
          id: nextId("exp"),
          role: "assistant",
          text: `Diagrama exportado com sucesso em: ${savedPath}`,
          mood: "smile",
        },
      ]);
    } catch (err) {
      setMood("cry");
      setMessages((prev) => [
        ...prev,
        { id: nextId("expe"), role: "assistant", text: `Erro ao exportar: ${err}`, mood: "cry" },
      ]);
    }
  };

  const toggleVoiceRecording = async () => {
    if (recording) {
      setRecording(false);
      streamRef.current?.getTracks().forEach((t) => t.stop());
      const sampleRate = audioCtxRef.current?.sampleRate ?? 44100;
      await audioCtxRef.current?.close();

      const totalLen = pcmChunksRef.current.reduce((acc, c) => acc + c.length, 0);
      const merged = new Float32Array(totalLen);
      let offset = 0;
      for (const chunk of pcmChunksRef.current) {
        merged.set(chunk, offset);
        offset += chunk.length;
      }
      pcmChunksRef.current = [];
      const wavBytes = Array.from(encodeMonoWav16k(merged, sampleRate));
      try {
        const transcript = await invoke<string>("stt_transcribe_wav", { wavBytes });
        if (transcript.trim()) {
          await sendText(transcript);
        } else {
          setMood("idle");
        }
      } catch (err) {
        setMood("cry");
        setMessages((prev) => [
          ...prev,
          { id: nextId("stt"), role: "assistant", text: `STT Offline: ${err}`, mood: "cry" },
        ]);
      }
      return;
    }

    try {
      if (!navigator.mediaDevices?.getUserMedia) {
        throw new Error("captura de áudio não suportada neste WebView");
      }
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      streamRef.current = stream;
      const ctx = new AudioContext();
      audioCtxRef.current = ctx;
      const source = ctx.createMediaStreamSource(stream);
      const processor = ctx.createScriptProcessor(4096, 1, 1);
      pcmChunksRef.current = [];
      processor.onaudioprocess = (ev) => {
        const channel = ev.inputBuffer.getChannelData(0);
        pcmChunksRef.current.push(new Float32Array(channel));
      };
      source.connect(processor);
      processor.connect(ctx.destination);
      setRecording(true);
      setMood("listening");
    } catch (err) {
      streamRef.current?.getTracks().forEach((t) => t.stop());
      streamRef.current = null;
      setMood("cry");
      setMessages((prev) => [
        ...prev,
        { id: nextId("mic"), role: "assistant", text: `Microfone indisponível: ${err}`, mood: "cry" },
      ]);
    }
  };

  if (widgetMode !== "panel") {
    const quickOpen = widgetMode === "quick";
    return (
      <div className={`widget-quick ${quickAbove ? "above" : ""}`}>
        <div className="widget-quick-stack" ref={quickStackRef}>
          <FloatingAvatar
            avatarId={config.selected_avatar}
            mood={mood}
            activity={activity}
            badge={installBadge(modelInstall)}
            label={quickOpen ? "Fechar caixa rápida" : "Abrir assistente"}
            onActivate={quickOpen ? () => switchWidgetMode("avatar") : openQuickBox}
            onCloseAssistant={closeAssistant}
          />
          {quickOpen && (
            <QuickBox
              setup={<ModelSetupCard install={modelInstall} />}
              value={input}
              onChange={setInput}
              onSubmit={handleQuickSubmit}
              onAction={handleQuickAction}
              onExpand={() => switchWidgetMode("panel")}
              onClose={() => switchWidgetMode("avatar")}
              reply={quickReply}
              active={quickActive}
              busy={busy}
            />
          )}
        </div>
      </div>
    );
  }

  return (
    <div className="widget-shell">
      {/* Sem moldura nativa: arrastar o cabeçalho move a janela (botões continuam clicáveis). */}
      <header className="widget-header" data-tauri-drag-region="deep">
        <div className="header-left">
          <AvatarStage avatarId={config.selected_avatar} mood={mood} activity={activity} compact />
          <div>
            <div className="brand-row">
              <strong>Smartar</strong>
              {lastLatencyMs !== null && (
                <span className={`sla-pill ${lastLatencyMs <= 5000 ? "ok" : "warn"}`}>
                  {lastLatencyMs} ms
                </span>
              )}
            </div>
            <LlmPowerSwitch status={llmStatus} onChangeMode={handlePowerModeChange} />
          </div>
        </div>

        <div className="header-actions">
          <button
            type="button"
            className={`icon-btn ${autoSpeak ? "active" : ""}`}
            title={autoSpeak ? "Desativar resposta por voz" : "Ativar resposta por voz (TTS offline)"}
            onClick={() => {
              if (autoSpeak) {
                invoke("tts_stop").catch(() => {});
                if (speakTimerRef.current !== null) {
                  window.clearTimeout(speakTimerRef.current);
                  speakTimerRef.current = null;
                  setMood("idle");
                }
              }
              setAutoSpeak((v) => !v);
            }}
          >
            {autoSpeak ? <Volume2 size={16} /> : <VolumeX size={16} />}
          </button>
          <button
            type="button"
            className={`icon-btn ${config.always_on_top ? "active" : ""}`}
            title="Fixar sempre no topo"
            onClick={toggleAlwaysOnTop}
          >
            <Pin size={16} />
          </button>
          <button
            type="button"
            className="icon-btn"
            title="Recolher para o avatar"
            onClick={() => switchWidgetMode("avatar")}
          >
            <Minimize2 size={16} />
          </button>
        </div>
      </header>

      <nav className="widget-tabs">
        <button
          type="button"
          className={activeTab === "chat" ? "active" : ""}
          onClick={() => setActiveTab("chat")}
        >
          Assistente
        </button>
        <button
          type="button"
          className={activeTab === "avatars" ? "active" : ""}
          onClick={() => setActiveTab("avatars")}
        >
          Avatares
        </button>
        <button
          type="button"
          className={activeTab === "logs" ? "active" : ""}
          onClick={() => {
            setActiveTab("logs");
            refreshLogs();
          }}
        >
          Logs (.txt)
        </button>
      </nav>

      {activeTab === "chat" && (
        <>
          <div className="quick-chips">
            <button type="button" onClick={() => sendText("Qual o consumo de memória?")}>
              <Activity size={13} /> Memória
            </button>
            <button type="button" onClick={() => sendText("Quais aplicativos estão abertos?")}>
              Apps Abertos
            </button>
            <button
              type="button"
              onClick={() => setPendingSearchQuery(input.trim() || "inteligencia artificial")}
            >
              <Globe size={13} /> Pesquisar Web
            </button>
            <button type="button" onClick={() => sendText("Quais arquivos eu abri ou alterei?")}>
              <FileText size={13} /> Memória Arquivos
            </button>
          </div>

          <ModelSetupCard install={modelInstall} />
          <main className="chat-feed">
            {messages.map((m) => (
              <div key={m.id} className={`msg msg-${m.role}`}>
                <div className="msg-bubble">
                  <p>{m.text}</p>
                  {m.mermaid && (
                    <MermaidPanel
                      output={m.mermaid}
                      onExport={(fmt, svg) =>
                        handleExportMermaid(m.mermaid!.mermaid_code, fmt, svg)
                      }
                    />
                  )}
                  {m.latencyMs !== undefined && (
                    <span className="msg-meta">{m.latencyMs} ms</span>
                  )}
                </div>
              </div>
            ))}
          </main>

          {pendingTerminalCmd && (
            <div className="confirm-banner">
              <span>Executar no terminal: <code>{pendingTerminalCmd}</code>?</span>
              <div>
                <button type="button" onClick={() => setPendingTerminalCmd(null)}>Cancelar</button>
                <button type="button" className="btn-primary" onClick={handleConfirmTerminal}>
                  Confirmar
                </button>
              </div>
            </div>
          )}

          <form
            className="chat-input-bar"
            onSubmit={(e) => {
              e.preventDefault();
              sendText();
            }}
          >
            <button
              type="button"
              className={`icon-btn ${recording ? "recording" : ""}`}
              title="Ouvir por voz (STT Offline)"
              onClick={toggleVoiceRecording}
            >
              {recording ? <MicOff size={17} /> : <Mic size={17} />}
            </button>
            <input
              type="text"
              value={input}
              onChange={(e) => setInput(e.target.value)}
              placeholder="Peça um app, pesquisa, Mermaid ou pergunte..."
            />
            <button type="submit" className="send-btn" disabled={busy}>
              <Send size={16} />
            </button>
          </form>
        </>
      )}

      {activeTab === "avatars" && (
        <section className="avatar-catalog" data-testid="avatar-catalog">
          <div className="avatar-preview-hero">
            <AvatarStage avatarId={config.selected_avatar} mood={mood} />
            <div className="mood-tester">
              <span className="muted">Testar reações:</span>
              <div className="mood-buttons">
                {AVATAR_MOODS.map((m) => (
                  <button
                    key={m}
                    type="button"
                    className={mood === m ? "active" : ""}
                    onClick={() => setMood(m)}
                  >
                    {m}
                  </button>
                ))}
              </div>
            </div>
          </div>

          <div className="avatar-list">
            {AVATAR_CATALOG.map((av) => (
              <button
                key={av.id}
                type="button"
                className={`avatar-card ${config.selected_avatar === av.id ? "selected" : ""}`}
                aria-pressed={config.selected_avatar === av.id}
                onClick={() => handleSelectAvatar(av.id)}
              >
                <AvatarStage avatarId={av.id} mood="smile" compact />
                <div>
                  <strong>{av.name}</strong>
                  <small>{av.tagline}</small>
                </div>
              </button>
            ))}
          </div>
        </section>
      )}

      {activeTab === "logs" && (
        <LogsDrawer
          snapshot={logsSnapshot}
          bridgeToken={config.browser_bridge_token}
          bridgePort={config.browser_bridge_port}
          onRefresh={refreshLogs}
        />
      )}

      {pendingSearchQuery && (
        <SearchEngineModal
          query={pendingSearchQuery}
          onConfirm={handleConfirmSearch}
          onCancel={() => setPendingSearchQuery(null)}
        />
      )}
    </div>
  );
};
