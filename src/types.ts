export type LlmPowerMode = "auto" | "on" | "off";

export type LlmRuntimeState =
  | "off"
  | "sleeping"
  | "starting"
  | "ready"
  | "generating"
  | "missing_model";

export const AVATAR_MOODS = [
  "idle",
  "listening",
  "thinking",
  "speaking",
  "smile",
  "cry",
  "angry",
  "nauseous",
  "flu",
  "migraine",
] as const;

export type AvatarMood = (typeof AVATAR_MOODS)[number];

/**
 * Loops extras da skin: rotinas do dia que o avatar faz sozinho conforme o horário e "working",
 * mostrado enquanto o assistente processa um pedido (humor "thinking").
 */
export const ACTIVITIES = ["coffee", "lunch", "dinner", "water", "working"] as const;

/** Loops de combate, só das skins de lutadores: explosão de chi, chutes, socos e esferas do dragão. */
export const FIGHT_ACTIVITIES = ["chi", "kick", "fight", "dragon_ball"] as const;

export type Activity = (typeof ACTIVITIES)[number] | (typeof FIGHT_ACTIVITIES)[number];

export function isAvatarMood(value: string): value is AvatarMood {
  return (AVATAR_MOODS as readonly string[]).includes(value);
}

export interface LlmStatusSnapshot {
  power_mode: LlmPowerMode;
  runtime_state: LlmRuntimeState;
  model_name: string;
  model_size_mb: number;
  estimated_ram_mb: number;
  last_boot_ms: number | null;
  model_exists: boolean;
}

export interface FileActivity {
  opened: string[];
  modified: string[];
  consumed: string[];
}

export interface MermaidOutput {
  title: string;
  items: string[];
  mermaid_code: string;
  used_llm: boolean;
}

export interface AssistantReply {
  text: string;
  intent: string;
  mood: AvatarMood;
  latency_ms: number;
  llm_status: LlmStatusSnapshot;
  prompt_search_engines: string | null;
  pending_terminal_command: string | null;
  mermaid: MermaidOutput | null;
  files: FileActivity;
}

export interface ProcessSummary {
  pid: number;
  name: string;
  memory_mb: number;
}

export interface TelemetrySnapshot {
  total_memory_mb: number;
  used_memory_mb: number;
  available_memory_mb: number;
  ram_usage_percent: number;
  cpu_usage_percent: number;
  /** Uso de cada núcleo lógico; ausente em backends antigos. */
  cpu_cores_percent?: number[];
  os_name: string;
  top_processes: ProcessSummary[];
}

/** Clima atual (WeatherAPI) para o botão Clima da caixa rápida. */
export interface WeatherSnapshot {
  location: string;
  temp_c: number;
  feels_like_c: number;
  humidity: number;
  wind_kph: number;
  condition: string;
  /** Horário local da medição, "AAAA-MM-DD HH:MM". */
  last_updated: string;
}

export interface LogsSnapshot {
  /** Log do dia: "data hora - ação - prompt - resultado", uma ação por linha. */
  daily?: string[];
  daily_path?: string;
  interactions: string[];
  errors: string[];
  interactions_path: string;
  errors_path: string;
}

export interface ChatMessageItem {
  id: string;
  role: "user" | "assistant";
  text: string;
  latencyMs?: number;
  mood?: AvatarMood;
  mermaid?: MermaidOutput | null;
}

export type AppLocale = "pt" | "en" | "es";

export interface SystemLocaleInfo {
  locale: AppLocale;
  raw_tag: string;
  language_name: string;
}

export interface ActiveTimerSnapshot {
  id: string;
  label: string;
  total_secs: number;
  fires_at_epoch_ms: number;
  fires_at_hm: string;
}

export interface TimerFiredEvent {
  id: string;
  label: string;
  fired_at_hm: string;
  message: string;
}

export type PerformanceProfile = "auto" | "performance" | "balanced" | "quality";

export interface PerformanceTuning {
  llm_ctx: number;
  llm_batch: number;
  llm_ubatch: number;
  llm_gpu_layers: number;
  llm_no_warmup: boolean;
  llm_idle_shutdown_secs: number;
  min_free_ram_mb: number;
  render_antialias: boolean;
  render_max_dpr: number;
  render_use_pmrem: boolean;
  render_focused_fps: number;
  render_background_fps: number;
}

export interface HardwareProfileSnapshot {
  total_ram_mb: number;
  available_ram_mb: number;
  cpu_cores: number;
  is_low_spec: boolean;
  configured_profile: PerformanceProfile;
  effective_profile: PerformanceProfile;
  tuning: PerformanceTuning;
}

export interface AsmonuxAssisConfig {
  selected_avatar: string;
  llm_power_mode: LlmPowerMode;
  always_on_top: boolean;
  browser_bridge_port: number;
  browser_bridge_token: string;
  performance_profile?: PerformanceProfile;
  /** Localização do clima: pelo IP (padrão) ou pela cidade cadastrada. */
  weather_location_mode?: WeatherLocationMode;
  weather_city?: string;
}

export type WeatherLocationMode = "ip" | "cadastro";
