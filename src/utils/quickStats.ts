import type { TelemetrySnapshot, WeatherSnapshot } from "../types";

/** Uma linha do resultado: rótulo à esquerda, valor alinhado à direita e um detalhe discreto opcional. */
export interface QuickRow {
  label: string;
  value?: string;
  detail?: string;
}

/** Resultado de um filtro da caixa rápida: título, um item por linha e o totalizador no rodapé. */
export interface QuickResult {
  title: string;
  rows: QuickRow[];
  total: QuickRow;
}

const decimal = (n: number) =>
  n.toLocaleString("pt-BR", { minimumFractionDigits: 1, maximumFractionDigits: 1 });
const clampPct = (n: number) => Math.round(Math.min(100, Math.max(0, n)));
const gb = (mb: number) => `${decimal(mb / 1024)} GB`;

export function formatMemory(t: TelemetrySnapshot): QuickResult {
  // No macOS "available" conta só páginas totalmente livres (quase 0); total - usado reflete o que dá para usar.
  const used = Math.min(t.used_memory_mb, t.total_memory_mb);
  const free = t.total_memory_mb - used;
  const usedPct = t.total_memory_mb > 0 ? clampPct((used / t.total_memory_mb) * 100) : 0;
  return {
    title: "Memória RAM",
    rows: [
      { label: "Em uso", value: gb(used), detail: `${usedPct}%` },
      { label: "Livre", value: gb(free), detail: `${100 - usedPct}%` },
    ],
    total: { label: "Total", value: gb(t.total_memory_mb) },
  };
}

export function formatCpu(t: TelemetrySnapshot): QuickResult {
  const cores = t.cpu_cores_percent ?? [];
  return {
    title: cores.length > 0 ? `CPU · ${cores.length} núcleos` : "CPU",
    rows: cores.map((pct, i) => ({ label: `Núcleo ${i + 1}`, value: `${clampPct(pct)}%` })),
    total: { label: "Uso total", value: `${clampPct(t.cpu_usage_percent)}%` },
  };
}

export function formatOpenApps(apps: string[]): QuickResult {
  const names = [...new Set(apps.map((a) => a.trim()).filter(Boolean))];
  return {
    title: "Apps em execução",
    rows: names.map((label) => ({ label })),
    total: { label: "Total", value: `${names.length} ${names.length === 1 ? "app" : "apps"}` },
  };
}

const celsius = (n: number) => `${decimal(n)}°C`;

export function formatWeather(w: WeatherSnapshot): QuickResult {
  const hora = w.last_updated.split(" ")[1] ?? w.last_updated;
  return {
    title: `Clima · ${w.location}`,
    rows: [
      { label: "Temperatura", value: celsius(w.temp_c), detail: w.condition },
      { label: "Sensação térmica", value: celsius(w.feels_like_c) },
      { label: "Umidade", value: `${Math.round(w.humidity)}%` },
      { label: "Vento", value: `${Math.round(w.wind_kph)} km/h` },
    ],
    total: { label: "Atualizado às", value: hora },
  };
}

/** Versão em texto, para o histórico do painel completo. */
export function quickResultText(result: QuickResult): string {
  const line = (row: QuickRow) =>
    row.value ? `${row.label}: ${row.value}${row.detail ? ` (${row.detail})` : ""}` : `• ${row.label}`;
  return [result.title, ...result.rows.map(line), line(result.total)].join("\n");
}
