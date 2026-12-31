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
import { AVATAR_CATALOG, getAllAvatars, type AvatarDefinition } from "./avatars/catalog";
import {
  deleteCustomAvatar,
  importCustomGlbAvatar,
  importCustomSpriteAvatar,
  loadCustomAvatars,
} from "./avatars/customAvatars";
import { AvatarStage } from "./components/AvatarStage";
import { FloatingAvatar } from "./components/FloatingAvatar";
import { LlmPowerSwitch } from "./components/LlmPowerSwitch";
import { LogsDrawer } from "./components/LogsDrawer";
import { installBadge, ModelSetupCard, useModelInstall } from "./components/ModelSetup";
import { QuickBox, type QuickAction } from "./components/QuickBox";
import { SearchEngineModal } from "./components/SearchEngineModal";

const MermaidPanel = React.lazy(() =>
  import("./components/MermaidPanel").then((m) => ({ default: m.MermaidPanel }))
);
import { AVATAR_MOODS } from "./types";
import type {
  ActiveTimerSnapshot,
  Activity as DailyActivity,
  AppLocale,
  AssistantReply,
  AvatarMood,
  ChatMessageItem,
  LlmPowerMode,
  LlmStatusSnapshot,
  LogsSnapshot,
  WeatherSnapshot,
  WeatherLocationMode,
  AsmonuxAssisConfig,
  HardwareProfileSnapshot,
  PerformanceProfile,
  SystemLocaleInfo,
  TelemetrySnapshot,
  TimerFiredEvent,
} from "./types";
import { encodeMonoWav16k } from "./utils/audioWav";
import { activityAt } from "./utils/dailyRoutine";
import {
  formatCpu,
  formatMemory,
  formatOpenApps,
  formatWeather,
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
  model_name: "asmonux-assis-typed-q4_k_m.gguf",
  model_size_mb: 0,
  estimated_ram_mb: 0,
  last_boot_ms: null,
  model_exists: false,
};

function formatCountdown(remainingMs: number): string {
  const totalSecs = Math.max(0, Math.ceil(remainingMs / 1000));
  const h = Math.floor(totalSecs / 3600);
  const m = Math.floor((totalSecs % 3600) / 60);
  const s = totalSecs % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  return h > 0 ? `${pad(h)}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}

let sharedAlarmAudioCtx: AudioContext | null = null;

function ensureAlarmAudioContext(): AudioContext | null {
  try {
    const AudioCtx =
      window.AudioContext ||
      (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!AudioCtx) return null;
    if (!sharedAlarmAudioCtx || sharedAlarmAudioCtx.state === "closed") {
      sharedAlarmAudioCtx = new AudioCtx();
    }
    if (sharedAlarmAudioCtx.state === "suspended") {
      sharedAlarmAudioCtx.resume().catch(() => {});
    }
    return sharedAlarmAudioCtx;
  } catch {
    return null;
  }
}

function playAlarmChime(): void {
  try {
    const ctx = ensureAlarmAudioContext();
    if (!ctx) return;
    const triggerNotes = () => {
      // Toque harmônico ascendente estilo Alexa (C5 -> E5 -> G5 -> C6)
      const notes = [523.25, 659.25, 783.99, 1046.5];
      const base = ctx.currentTime + 0.01;
      notes.forEach((freq, idx) => {
        const osc = ctx.createOscillator();
        const gain = ctx.createGain();
        osc.type = "triangle";
        osc.frequency.value = freq;
        const start = base + idx * 0.14;
        gain.gain.setValueAtTime(0.001, start);
        gain.gain.exponentialRampToValueAtTime(0.32, start + 0.025);
        gain.gain.exponentialRampToValueAtTime(0.001, start + 0.34);
        osc.connect(gain);
        gain.connect(ctx.destination);
        osc.start(start);
        osc.stop(start + 0.36);
      });
    };
    if (ctx.state === "suspended") {
      ctx.resume().then(triggerNotes).catch(() => {});
    } else {
      triggerNotes();
    }
  } catch {
    // Web Audio indisponível no ambiente de teste
  }
}

function detectBrowserLocale(): AppLocale {
  const lang = (typeof navigator !== "undefined" ? navigator.language : "pt").toLowerCase();
  if (lang.startsWith("pt")) return "pt";
  if (lang.startsWith("es")) return "es";
  return "en";
}

const TIMER_UI_TEXT: Record<
  AppLocale,
  {
    activeHeader: (n: number) => string;
    cancelAll: string;
    cancelOne: string;
    defaultFired: string;
    ringingTitle: string;
    ringingBadge: string;
    stopBtn: string;
    snoozeBtn: string;
  }
> = {
  pt: {
    activeHeader: (n) => `Alarmes ativos (${n})`,
    cancelAll: "Cancelar todos",
    cancelOne: "Cancelar alarme",
    defaultFired: "⏰ Alarme disparado!",
    ringingTitle: "⏰ Alarme tocando!",
    ringingBadge: "⏰ TOCANDO!",
    stopBtn: "⏹ Parar",
    snoozeBtn: "💤 +5 min",
  },
  en: {
    activeHeader: (n) => `Active alarms (${n})`,
    cancelAll: "Cancel all",
    cancelOne: "Cancel alarm",
    defaultFired: "⏰ Alarm fired!",
    ringingTitle: "⏰ Alarm ringing!",
    ringingBadge: "⏰ RINGING!",
    stopBtn: "⏹ Stop",
    snoozeBtn: "💤 +5 min",
  },
  es: {
    activeHeader: (n) => `Alarmas activas (${n})`,
    cancelAll: "Cancelar todas",
    cancelOne: "Cancelar alarma",
    defaultFired: "⏰ ¡Alarma activada!",
    ringingTitle: "⏰ ¡Alarma sonando!",
    ringingBadge: "⏰ ¡SONANDO!",
    stopBtn: "⏹ Parar",
    snoozeBtn: "💤 +5 min",
  },
};

export const App: React.FC = () => {
  const [config, setConfig] = useState<AsmonuxAssisConfig>({
    selected_avatar: "smartbot",
    llm_power_mode: "auto",
    always_on_top: false,
    browser_bridge_port: 47891,
    browser_bridge_token: "",
    performance_profile: "auto",
  });
  const [hwProfile, setHwProfile] = useState<HardwareProfileSnapshot | null>(null);
  const [savingProfile, setSavingProfile] = useState(false);
  const [weatherCityDraft, setWeatherCityDraft] = useState("");
  const [weatherMsg, setWeatherMsg] = useState<string | null>(null);
  const [savingWeather, setSavingWeather] = useState(false);
  const [llmStatus, setLlmStatus] = useState<LlmStatusSnapshot>(DEFAULT_LLM_STATUS);
  const [mood, setMood] = useState<AvatarMood>("smile");
  const [messages, setMessages] = useState<ChatMessageItem[]>([
    {
      id: "welcome",
      role: "assistant",
      text: "Olá! Sou o Asmonux.Assis. Posso abrir apps, interagir com Office/Terminal/Navegador, gerar gráficos Mermaid e conversar offline em < 5s.",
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
  const [previewActivity, setPreviewActivity] = useState<DailyActivity | null>(null);
  const [allAvatars, setAllAvatars] = useState<AvatarDefinition[]>(() => getAllAvatars());
  const [showImportBox, setShowImportBox] = useState(false);
  const [importName, setImportName] = useState("");
  const [importTagline, setImportTagline] = useState("");
  const [importColor, setImportColor] = useState("#22c55e");
  const [importMainFile, setImportMainFile] = useState<File | null>(null);
  const [importLunchFile, setImportLunchFile] = useState<File | null>(null);
  const [importStatus, setImportStatus] = useState<{ text: string; error?: boolean } | null>(null);
  const [importingAvatar, setImportingAvatar] = useState(false);
  const [activeTab, setActiveTab] = useState<"chat" | "avatars" | "settings" | "logs">("chat");
  const [autoSpeak, setAutoSpeak] = useState(false);
  const [recording, setRecording] = useState(false);
  const [pendingSearchQuery, setPendingSearchQuery] = useState<string | null>(null);
  const [pendingTerminalCmd, setPendingTerminalCmd] = useState<string | null>(null);
  const [logsSnapshot, setLogsSnapshot] = useState<LogsSnapshot | null>(null);
  const [lastLatencyMs, setLastLatencyMs] = useState<number | null>(null);
  const [activeTimers, setActiveTimers] = useState<ActiveTimerSnapshot[]>([]);
  const [ringingAlarms, setRingingAlarms] = useState<TimerFiredEvent[]>([]);
  const [showQuickTimers, setShowQuickTimers] = useState(true);
  const [timerNowMs, setTimerNowMs] = useState<number>(() => Date.now());
  const [osLocale, setOsLocale] = useState<AppLocale>(() => detectBrowserLocale());

  const audioCtxRef = useRef<AudioContext | null>(null);
  const speakTimerRef = useRef<number | null>(null);
  const streamRef = useRef<MediaStream | null>(null);
  const pcmChunksRef = useRef<Float32Array[]>([]);
  const quickStackRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    // Abre só com o avatar, no canto superior direito da tela.
    applyWindowMode("avatar", { dock: true });
    invoke<AsmonuxAssisConfig>("get_config")
      .then((cfg) => {
        setConfig(cfg);
        setWeatherCityDraft(cfg.weather_city ?? "");
      })
      .catch(() => {});
    invoke<HardwareProfileSnapshot>("get_hardware_profile")
      .then((snap) => {
        if (snap?.effective_profile) setHwProfile(snap);
      })
      .catch(() => {});
    invoke<LlmStatusSnapshot>("get_llm_status").then(setLlmStatus).catch(() => {});
    invoke<SystemLocaleInfo>("get_system_locale")
      .then((info) => {
        if (info?.locale) setOsLocale(info.locale);
      })
      .catch(() => {});
    invoke<ActiveTimerSnapshot[]>("list_active_timers")
      .then((list) => {
        if (Array.isArray(list)) setActiveTimers(list);
      })
      .catch(() => {});
    invoke<TimerFiredEvent[]>("list_ringing_alarms")
      .then((list) => {
        if (Array.isArray(list)) setRingingAlarms(list);
      })
      .catch(() => {});
    loadCustomAvatars()
      .then(() => setAllAvatars(getAllAvatars()))
      .catch(() => {});

    const unlistenLlm = listen<LlmStatusSnapshot>("llm-status-changed", (ev) => {
      setLlmStatus(ev.payload);
    });
    const unlistenTimers = listen<ActiveTimerSnapshot[]>("timers-updated", (ev) => {
      if (Array.isArray(ev.payload)) {
        setActiveTimers((prev) => {
          if (ev.payload.length > prev.length) {
            setShowQuickTimers(true);
          }
          return ev.payload;
        });
        setTimerNowMs(Date.now());
      }
    });
    const unlistenRinging = listen<TimerFiredEvent[]>("ringing-updated", (ev) => {
      if (Array.isArray(ev.payload)) {
        setRingingAlarms(ev.payload);
      }
    });
    // Desbloqueia o AudioContext no primeiro clique ou tecla para o WebKitGTK/Safari permitir o toque do alarme.
    const unlockAudio = () => {
      ensureAlarmAudioContext();
    };
    window.addEventListener("pointerdown", unlockAudio, { passive: true });
    window.addEventListener("keydown", unlockAudio, { passive: true });

    const unlistenTimerFired = listen<TimerFiredEvent>("timer-fired", (ev) => {
      const msg = ev.payload?.message || "⏰ Alarme disparado!";
      if (ev.payload) {
        setRingingAlarms((prev) =>
          prev.some((r) => r.id === ev.payload.id) ? prev : [...prev, ev.payload]
        );
      }
      setShowQuickTimers(true);
      setMood("smile");
      setQuickActive(null);
      setQuickReply(msg);
      setMessages((prev) => [
        ...prev,
        { id: nextId("alarm"), role: "assistant", text: msg, mood: "smile" },
      ]);
      setWidgetMode((prev) => (prev === "avatar" ? "quick" : prev));
    });
    return () => {
      window.removeEventListener("pointerdown", unlockAudio);
      window.removeEventListener("keydown", unlockAudio);
      unlistenLlm.then((u) => u()).catch(() => {});
      unlistenTimers.then((u) => u()).catch(() => {});
      unlistenRinging.then((u) => u()).catch(() => {});
      unlistenTimerFired.then((u) => u()).catch(() => {});
      if (speakTimerRef.current !== null) window.clearTimeout(speakTimerRef.current);
    };
  }, []);

  // Toque em loop estilo Alexa enquanto houver alarme disparado (auto-silencia após 3 min).
  useEffect(() => {
    if (ringingAlarms.length === 0) return;
    playAlarmChime();
    let ticks = 0;
    const id = window.setInterval(() => {
      ticks += 1;
      if (ticks >= 68) {
        window.clearInterval(id);
        return;
      }
      playAlarmChime();
    }, 2600);
    return () => window.clearInterval(id);
  }, [ringingAlarms.length]);

  useEffect(() => {
    if (activeTimers.length === 0) return;
    setTimerNowMs(Date.now());
    const id = window.setInterval(() => setTimerNowMs(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [activeTimers.length]);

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
  }, [widgetMode, ringingAlarms.length, activeTimers.length]);

  const switchWidgetMode = (mode: WidgetMode) => {
    document.documentElement.dataset.widgetMode = mode;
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
          : action === "clima"
            ? formatWeather(await invoke<WeatherSnapshot>("get_weather"))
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

  const readFileAsDataUrl = (file: File): Promise<string> =>
    new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(String(reader.result || ""));
      reader.onerror = () => reject(new Error("Falha ao ler arquivo."));
      reader.readAsDataURL(file);
    });

  const handleImportNewAvatar = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!importMainFile || importingAvatar) return;
    const chosenName =
      importName.trim() ||
      importMainFile.name.replace(/\.(glb|webp|png|jpe?g)$/i, "").replace(/[-_]+/g, " ");
    setImportingAvatar(true);
    setImportStatus(null);
    try {
      let created: AvatarDefinition;
      if (importMainFile.name.toLowerCase().endsWith(".glb")) {
        const glbBytes = await importMainFile.arrayBuffer();
        const thumbDataUrl = importLunchFile ? await readFileAsDataUrl(importLunchFile) : undefined;
        const res = await importCustomGlbAvatar({
          name: chosenName,
          tagline: importTagline,
          primaryColor: importColor,
          glbBytes,
          thumbDataUrl,
        });
        created = res.avatar;
      } else {
        const idleDataUrl = await readFileAsDataUrl(importMainFile);
        const lunchDataUrl = importLunchFile ? await readFileAsDataUrl(importLunchFile) : undefined;
        const res = await importCustomSpriteAvatar({
          name: chosenName,
          tagline: importTagline,
          primaryColor: importColor,
          idleDataUrl,
          lunchDataUrl,
        });
        created = res.avatar;
      }
      setAllAvatars(getAllAvatars());
      await handleSelectAvatar(created.id);
      setImportName("");
      setImportTagline("");
      setImportMainFile(null);
      setImportLunchFile(null);
      setImportStatus({ text: `Avatar "${created.name}" importado e ativado!` });
    } catch (err) {
      setImportStatus({ text: String(err instanceof Error ? err.message : err), error: true });
    } finally {
      setImportingAvatar(false);
    }
  };

  const handleDeleteCustomAvatar = async (avatarId: string) => {
    await deleteCustomAvatar(avatarId);
    const updated = getAllAvatars();
    setAllAvatars(updated);
    if (config.selected_avatar === avatarId) {
      await handleSelectAvatar(AVATAR_CATALOG[0].id);
    }
  };

  /** Salva a localização do clima. Em erro (ex.: modo cidade sem cidade), mantém o estado anterior. */
  const saveWeatherLocation = async (mode: WeatherLocationMode, city: string) => {
    setSavingWeather(true);
    setWeatherMsg(null);
    try {
      const updated = await invoke<AsmonuxAssisConfig>("set_weather_location", { mode, city: city.trim() });
      setConfig(updated);
      setWeatherCityDraft(updated.weather_city ?? "");
      setWeatherMsg(
        updated.weather_location_mode === "cadastro"
          ? `Clima por cidade cadastrada: ${updated.weather_city}.`
          : "Clima pela localização do IP."
      );
    } catch (err) {
      setWeatherMsg(String(err));
    } finally {
      setSavingWeather(false);
    }
  };

  const handleSelectPerformanceProfile = async (profile: PerformanceProfile) => {
    setSavingProfile(true);
    setConfig((prev) => ({ ...prev, performance_profile: profile }));
    try {
      const updated = await invoke<HardwareProfileSnapshot>("set_performance_profile", { profile });
      if (updated?.effective_profile) setHwProfile(updated);
    } catch {
      // Safe fallback in browser-only tests
      setHwProfile((prev) =>
        prev
          ? {
              ...prev,
              configured_profile: profile,
              effective_profile:
                profile === "auto" ? (prev.is_low_spec ? "performance" : "balanced") : profile,
            }
          : prev
      );
    } finally {
      setSavingProfile(false);
    }
  };

  const effectiveQualityPreset: PerformanceProfile =
    hwProfile?.effective_profile ??
    (config.performance_profile && config.performance_profile !== "auto"
      ? config.performance_profile
      : "balanced");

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
    overrideText?: string,
    forceSpeak = false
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

      if ((autoSpeak || forceSpeak) && reply.text) {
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
        defaultPath: `asmonux-assis-diagram.${format}`,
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
          await sendText(transcript, true);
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
      // Barge-in: interrompe qualquer fala em andamento assim que o usuário começa a gravar.
      if (speakTimerRef.current !== null) {
        window.clearTimeout(speakTimerRef.current);
        speakTimerRef.current = null;
      }
      invoke("tts_stop").catch(() => {});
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

  const handleCancelTimer = async (id: string) => {
    setActiveTimers((prev) => prev.filter((t) => t.id !== id));
    try {
      const remaining = await invoke<ActiveTimerSnapshot[]>("cancel_timer", { id });
      if (Array.isArray(remaining)) setActiveTimers(remaining);
    } catch {
      // Safe fallback
    }
  };

  const handleCancelAllTimers = async () => {
    setActiveTimers([]);
    try {
      await invoke<ActiveTimerSnapshot[]>("cancel_all_timers");
    } catch {
      // Safe fallback
    }
  };

  const handleDismissRinging = async (id?: string) => {
    setRingingAlarms((prev) => (id ? prev.filter((r) => r.id !== id) : []));
    try {
      const remaining = await invoke<TimerFiredEvent[]>("dismiss_ringing_alarm", {
        id: id ?? null,
      });
      if (Array.isArray(remaining)) setRingingAlarms(remaining);
    } catch {
      // Safe fallback
    }
  };

  const handleSnoozeRinging = async (id?: string, durationSecs = 300) => {
    setRingingAlarms((prev) => (id ? prev.filter((r) => r.id !== id) : []));
    try {
      const active = await invoke<ActiveTimerSnapshot[]>("snooze_ringing_alarm", {
        id: id ?? null,
        durationSecs,
      });
      if (Array.isArray(active)) {
        setActiveTimers(active);
        setShowQuickTimers(true);
      }
    } catch {
      // Safe fallback
    }
  };

  const uiTimerText = TIMER_UI_TEXT[osLocale];

  const renderRingingBanner = (variant: "quick" | "panel") =>
    ringingAlarms.length > 0 ? (
      <div
        className={`ringing-banner ${variant}`}
        role="alert"
        data-testid="ringing-alarm-card"
      >
        <div className="ringing-banner-title">{uiTimerText.ringingTitle}</div>
        <div className="ringing-banner-sub">
          {ringingAlarms.map((r) => `${r.label} (${r.fired_at_hm})`).join(" · ")}
        </div>
        <div className="ringing-banner-actions">
          <button
            type="button"
            className="ringing-btn stop"
            onClick={() => handleDismissRinging()}
          >
            {uiTimerText.stopBtn}
          </button>
          <button
            type="button"
            className="ringing-btn snooze"
            onClick={() => handleSnoozeRinging(ringingAlarms[ringingAlarms.length - 1]?.id, 300)}
          >
            {uiTimerText.snoozeBtn}
          </button>
        </div>
      </div>
    ) : null;

  const renderTimerStrip = (variant: "quick" | "panel") =>
    activeTimers.length > 0 ? (
      <div className={`timer-strip ${variant}`} aria-live="polite" data-testid="active-timers">
        {activeTimers.length >= 2 && (
          <div className="timer-strip-header">
            <span>{uiTimerText.activeHeader(activeTimers.length)}</span>
            <button
              type="button"
              className="timer-strip-clear"
              onClick={handleCancelAllTimers}
            >
              {uiTimerText.cancelAll}
            </button>
          </div>
        )}
        {activeTimers.map((t) => (
          <div key={t.id} className="timer-pill">
            <span className="timer-pill-info" title={`${t.label} (${t.fires_at_hm})`}>
              <span className="timer-pill-clock">
                ⏱ {formatCountdown(t.fires_at_epoch_ms - timerNowMs)}
              </span>
              <span className="timer-pill-label">{t.label}</span>
            </span>
            <button
              type="button"
              className="timer-pill-cancel"
              aria-label={`${uiTimerText.cancelOne}: ${t.label}`}
              title={uiTimerText.cancelOne}
              onClick={() => handleCancelTimer(t.id)}
            >
              ✕
            </button>
          </div>
        ))}
      </div>
    ) : null;

  if (widgetMode !== "panel") {
    const quickOpen = widgetMode === "quick";
    const totalAlarmIndicators = activeTimers.length + ringingAlarms.length;
    const timerBadge =
      ringingAlarms.length > 0
        ? uiTimerText.ringingBadge
        : activeTimers.length > 0
        ? `⏱ ${formatCountdown(activeTimers[0].fires_at_epoch_ms - timerNowMs)}${
            activeTimers.length > 1 ? ` (+${activeTimers.length - 1})` : ""
          }`
        : undefined;
    return (
      <div className={`widget-quick ${quickAbove ? "above" : ""}`}>
        <div className="widget-quick-stack" ref={quickStackRef}>
          <FloatingAvatar
            avatarId={config.selected_avatar}
            mood={mood}
            activity={activity}
            badge={installBadge(modelInstall) ?? timerBadge}
            qualityPreset={effectiveQualityPreset}
            label={quickOpen ? "Fechar caixa rápida" : "Abrir assistente"}
            onActivate={quickOpen ? () => switchWidgetMode("avatar") : openQuickBox}
            onCloseAssistant={closeAssistant}
          />
          {quickOpen && (
            <QuickBox
              setup={<ModelSetupCard install={modelInstall} />}
              ringingBanner={renderRingingBanner("quick")}
              timers={showQuickTimers ? renderTimerStrip("quick") : null}
              timerCount={totalAlarmIndicators}
              timersOpen={showQuickTimers}
              timerRinging={ringingAlarms.length > 0}
              timerLabel={
                ringingAlarms.length > 0
                  ? uiTimerText.ringingTitle
                  : uiTimerText.activeHeader(activeTimers.length)
              }
              onToggleTimers={() => setShowQuickTimers((v) => !v)}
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
          <AvatarStage
            avatarId={config.selected_avatar}
            mood={mood}
            activity={activity}
            qualityPreset={effectiveQualityPreset}
            compact
          />
          <div>
            <div className="brand-row">
              <strong>Asmonux.Assis</strong>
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

      {renderRingingBanner("panel")}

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
          className={activeTab === "settings" ? "active" : ""}
          onClick={() => {
            setActiveTab("settings");
            invoke<HardwareProfileSnapshot>("get_hardware_profile")
              .then((snap) => {
                if (snap?.effective_profile) setHwProfile(snap);
              })
              .catch(() => {});
          }}
        >
          Config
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
          {renderTimerStrip("panel")}
          <main className="chat-feed">
            {messages.map((m) => (
              <div key={m.id} className={`msg msg-${m.role}`}>
                <div className="msg-bubble">
                  <p>{m.text}</p>
                  {m.mermaid && (
                    <React.Suspense fallback={<span className="msg-meta">Carregando diagrama...</span>}>
                      <MermaidPanel
                        output={m.mermaid}
                        onExport={(fmt, svg) =>
                          handleExportMermaid(m.mermaid!.mermaid_code, fmt, svg)
                        }
                      />
                    </React.Suspense>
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
            <AvatarStage
              avatarId={config.selected_avatar}
              mood={mood}
              activity={previewActivity ?? activity}
              size={116}
              interactive3d
            />
            <div className="mood-tester">
              <span className="muted">Testar reações:</span>
              <div className="mood-buttons">
                {AVATAR_MOODS.map((m) => (
                  <button
                    key={m}
                    type="button"
                    className={mood === m && !previewActivity ? "active" : ""}
                    onClick={() => {
                      setPreviewActivity(null);
                      setMood(m);
                    }}
                  >
                    {m}
                  </button>
                ))}
              </div>
              <div className="routine-tester">
                <span className="muted">Testar rotina:</span>
                <div className="mood-buttons">
                  <button
                    type="button"
                    className={previewActivity === null ? "active" : ""}
                    onClick={() => setPreviewActivity(null)}
                  >
                    Auto
                  </button>
                  <button
                    type="button"
                    className={previewActivity === "lunch" ? "active" : ""}
                    onClick={() => {
                      setMood("idle");
                      setPreviewActivity("lunch");
                    }}
                  >
                    Almoço (Shotgun)
                  </button>
                  <button
                    type="button"
                    className={previewActivity === "working" ? "active" : ""}
                    onClick={() => {
                      setMood("idle");
                      setPreviewActivity("working");
                    }}
                  >
                    Correndo
                  </button>
                  <button
                    type="button"
                    className={previewActivity === "coffee" ? "active" : ""}
                    onClick={() => {
                      setMood("idle");
                      setPreviewActivity("coffee");
                    }}
                  >
                    Café
                  </button>
                </div>
              </div>
            </div>
          </div>

          <div className="avatar-import-card" data-testid="avatar-import-card">
            <div className="avatar-import-head">
              <strong>+ Entrada para Novos Avatares (.glb 3D ou .webp/.png)</strong>
              <button
                type="button"
                className="btn-secondary"
                onClick={() => setShowImportBox((v) => !v)}
              >
                {showImportBox ? "Fechar" : "Importar avatar"}
              </button>
            </div>
            {showImportBox && (
              <form className="avatar-import-form" onSubmit={handleImportNewAvatar}>
                <input
                  type="text"
                  placeholder="Nome do personagem (ex.: Cyber Slayer)"
                  value={importName}
                  onChange={(e) => setImportName(e.target.value)}
                />
                <input
                  type="text"
                  placeholder="Descrição curta (opcional)"
                  value={importTagline}
                  onChange={(e) => setImportTagline(e.target.value)}
                />
                <div className="avatar-import-row">
                  <label className="avatar-file-btn">
                    <span>{importMainFile ? `✓ ${importMainFile.name}` : "Selecionar .glb / .webp / .png"}</span>
                    <input
                      type="file"
                      accept=".glb,.webp,.png,.jpg,.jpeg"
                      style={{ display: "none" }}
                      onChange={(e) => {
                        const f = e.target.files?.[0] ?? null;
                        setImportMainFile(f);
                        if (f && !importName.trim()) {
                          setImportName(f.name.replace(/\.(glb|webp|png|jpe?g)$/i, "").replace(/[-_]+/g, " "));
                        }
                      }}
                    />
                  </label>
                  <label className="avatar-file-btn">
                    <span>
                      {importLunchFile
                        ? `✓ ${importLunchFile.name}`
                        : importMainFile?.name.toLowerCase().endsWith(".glb")
                        ? "Miniatura (opcional)"
                        : "Loop almoço (opcional)"}
                    </span>
                    <input
                      type="file"
                      accept=".webp,.png,.jpg,.jpeg"
                      style={{ display: "none" }}
                      onChange={(e) => setImportLunchFile(e.target.files?.[0] ?? null)}
                    />
                  </label>
                  <label style={{ display: "inline-flex", alignItems: "center", gap: 4 }}>
                    <span>Cor:</span>
                    <input
                      type="color"
                      value={importColor}
                      onChange={(e) => setImportColor(e.target.value)}
                    />
                  </label>
                </div>
                <button
                  type="submit"
                  className="btn-primary"
                  disabled={!importMainFile || importingAvatar}
                >
                  {importingAvatar ? "Importando..." : "Adicionar ao catálogo"}
                </button>
                {importStatus && (
                  <div className={`avatar-import-msg ${importStatus.error ? "error" : ""}`}>
                    {importStatus.text}
                  </div>
                )}
              </form>
            )}
          </div>

          <div className="avatar-list">
            {allAvatars.map((av) => (
              <div key={av.id} className="avatar-card-row">
                <button
                  type="button"
                  className={`avatar-card ${config.selected_avatar === av.id ? "selected" : ""}`}
                  aria-pressed={config.selected_avatar === av.id}
                  onClick={() => handleSelectAvatar(av.id)}
                >
                  <AvatarStage avatarId={av.id} mood="smile" compact staticThumb />
                  <div>
                    <strong>{av.name}</strong>
                    <small>{av.tagline}</small>
                  </div>
                </button>
                {av.custom && (
                  <button
                    type="button"
                    className="avatar-delete-btn"
                    title={`Remover ${av.name}`}
                    aria-label={`Remover ${av.name}`}
                    onClick={() => handleDeleteCustomAvatar(av.id)}
                  >
                    ✕
                  </button>
                )}
              </div>
            ))}
          </div>
        </section>
      )}

      {activeTab === "settings" && (
        <section className="settings-panel" data-testid="settings-panel">
          <div className="settings-hw-card">
            <div className="settings-hw-head">
              <strong>Desempenho &amp; Qualidade</strong>
              <span className={`settings-hw-badge ${hwProfile?.is_low_spec ? "low" : "ok"}`}>
                {hwProfile?.is_low_spec ? "Modo Leve Recomendado" : "Hardware Padrão"}
              </span>
            </div>
            <p className="settings-hw-meta">
              {hwProfile
                ? `Detectado: ${(hwProfile.total_ram_mb / 1024).toFixed(1)} GB RAM (${hwProfile.available_ram_mb} MB livres) · ${hwProfile.cpu_cores} núcleos`
                : "Ajuste o equilíbrio entre leveza (Celeron / 4 GB) e máxima qualidade visual e de IA."}
            </p>
          </div>

          <div className="settings-profile-list" role="radiogroup" aria-label="Perfil de performance e qualidade">
            {(
              [
                {
                  id: "auto" as PerformanceProfile,
                  title: "Automático (Recomendado)",
                  badge:
                    hwProfile?.configured_profile === "auto"
                      ? `Ativo: ${hwProfile.effective_profile === "performance" ? "Performance" : "Equilibrado"}`
                      : "Adaptativo",
                  desc: "Detecta Celeron / ≤ 4 GB RAM e ativa o modo Performance automaticamente.",
                },
                {
                  id: "performance" as PerformanceProfile,
                  title: "⚡ Performance (Celeron / 4 GB)",
                  badge: "Mínimo consumo",
                  desc: "3D a 18 FPS sem anti-aliasing (1x DPR), IA com contexto 1024, dorme em 8 s e proteção Anti-OOM.",
                },
                {
                  id: "balanced" as PerformanceProfile,
                  title: "⚖️ Equilibrado",
                  badge: "Padrão",
                  desc: "3D PBR suave a 30 FPS (1.35x DPR), IA com contexto 2048 e desligamento em 15 s.",
                },
                {
                  id: "quality" as PerformanceProfile,
                  title: "✨ Qualidade Máxima",
                  badge: "60 FPS + IA 4K",
                  desc: "3D ultra-nítido a 60 FPS (2x Retina + PBR completo) e IA com contexto 4096 (dorme em 45 s).",
                },
              ] as const
            ).map((opt) => {
              const selected = (config.performance_profile ?? "auto") === opt.id;
              return (
                <button
                  key={opt.id}
                  type="button"
                  role="radio"
                  aria-checked={selected}
                  disabled={savingProfile}
                  className={`settings-profile-card ${selected ? "selected" : ""}`}
                  data-testid={`profile-opt-${opt.id}`}
                  onClick={() => handleSelectPerformanceProfile(opt.id)}
                >
                  <div className="settings-profile-top">
                    <strong>{opt.title}</strong>
                    <span className="settings-profile-pill">{opt.badge}</span>
                  </div>
                  <small>{opt.desc}</small>
                </button>
              );
            })}
          </div>

          <section className="settings-weather" aria-label="Clima">
            <div className="settings-hw-head">
              <strong>Clima</strong>
              <span className="settings-hw-badge ok">
                {config.weather_location_mode === "cadastro" ? "Cidade cadastrada" : "Pelo IP"}
              </span>
            </div>
            <div className="settings-weather-toggle">
              <span id="weather-cadastro-label">Usar cidade cadastrada</span>
              <button
                type="button"
                role="switch"
                aria-checked={config.weather_location_mode === "cadastro"}
                aria-labelledby="weather-cadastro-label"
                disabled={savingWeather}
                className={`settings-switch ${config.weather_location_mode === "cadastro" ? "on" : ""}`}
                data-testid="weather-mode-switch"
                onClick={() =>
                  saveWeatherLocation(
                    config.weather_location_mode === "cadastro" ? "ip" : "cadastro",
                    weatherCityDraft
                  )
                }
              >
                <span className="settings-switch-knob" />
              </button>
            </div>
            <p className="settings-hw-meta">
              Desligado: a localização vem do IP da conexão. Ligado: usa a cidade abaixo.
            </p>
            <form
              className="settings-weather-form"
              onSubmit={(e) => {
                e.preventDefault();
                saveWeatherLocation(config.weather_location_mode ?? "ip", weatherCityDraft);
              }}
            >
              <input
                type="text"
                className="form-control"
                placeholder="Ex.: Campinas"
                aria-label="Cidade do clima"
                maxLength={100}
                value={weatherCityDraft}
                onChange={(e) => setWeatherCityDraft(e.target.value)}
                data-testid="weather-city-input"
              />
              <button type="submit" className="btn btn-success" disabled={savingWeather}>
                Salvar
              </button>
            </form>
            {weatherMsg && (
              <div className="small text-muted mt-1" role="status" data-testid="weather-status">
                {weatherMsg}
              </div>
            )}
          </section>

          {hwProfile && (
            <div className="settings-specs-grid">
              <div>
                <span>FPS 3D (foco / fundo)</span>
                <strong>
                  {hwProfile.tuning.render_focused_fps} / {hwProfile.tuning.render_background_fps} FPS
                </strong>
              </div>
              <div>
                <span>Anti-Aliasing / PBR</span>
                <strong>
                  {hwProfile.tuning.render_antialias ? "Ligado" : "Leve (Off)"} · {hwProfile.tuning.render_max_dpr}x
                </strong>
              </div>
              <div>
                <span>Contexto IA / Batch</span>
                <strong>
                  {hwProfile.tuning.llm_ctx} tok · b={hwProfile.tuning.llm_batch}
                </strong>
              </div>
              <div>
                <span>IA dorme após</span>
                <strong>{hwProfile.tuning.llm_idle_shutdown_secs} s (0 MB idle)</strong>
              </div>
            </div>
          )}

          <div className="settings-toggles">
            <label className="settings-toggle-row">
              <span>Manter assistente sempre no topo das janelas</span>
              <input
                type="checkbox"
                checked={config.always_on_top}
                onChange={toggleAlwaysOnTop}
              />
            </label>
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
