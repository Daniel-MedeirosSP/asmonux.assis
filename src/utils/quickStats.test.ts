import { describe, expect, it } from "vitest";
import { formatCpu, formatMemory, formatOpenApps, formatWeather, quickResultText } from "./quickStats";
import type { TelemetrySnapshot } from "../types";

const TELEMETRY: TelemetrySnapshot = {
  total_memory_mb: 16384,
  used_memory_mb: 10035,
  available_memory_mb: 12,
  ram_usage_percent: 61.25,
  cpu_usage_percent: 13.4,
  cpu_cores_percent: [30.2, 10.6, 4.9, 7.8],
  os_name: "Darwin",
  top_processes: [{ pid: 1, name: "Chrome", memory_mb: 1229 }],
};

describe("resultados dos filtros da caixa rápida", () => {
  it("mem: em uso e livre em linhas separadas, total no rodapé", () => {
    expect(formatMemory(TELEMETRY)).toEqual({
      title: "Memória RAM",
      rows: [
        { label: "Em uso", value: "9,8 GB", detail: "61%" },
        // No macOS "available" vem quase zerado: livre = total - usado.
        { label: "Livre", value: "6,2 GB", detail: "39%" },
      ],
      total: { label: "Total", value: "16,0 GB" },
    });
  });

  it("cpu: um núcleo por linha e o uso total como totalizador", () => {
    expect(formatCpu(TELEMETRY)).toEqual({
      title: "CPU · 4 núcleos",
      rows: [
        { label: "Núcleo 1", value: "30%" },
        { label: "Núcleo 2", value: "11%" },
        { label: "Núcleo 3", value: "5%" },
        { label: "Núcleo 4", value: "8%" },
      ],
      total: { label: "Uso total", value: "13%" },
    });
    // Sem dados por núcleo, mostra só o total.
    expect(formatCpu({ ...TELEMETRY, cpu_cores_percent: undefined }).rows).toEqual([]);
  });

  it("ar: cada app em uma linha, sem repetição, e a contagem no total", () => {
    expect(formatOpenApps(["Safari", "Safari", " Terminal ", ""])).toEqual({
      title: "Apps em execução",
      rows: [{ label: "Safari" }, { label: "Terminal" }],
      total: { label: "Total", value: "2 apps" },
    });
    expect(formatOpenApps(["Finder"]).total.value).toBe("1 app");
    expect(formatOpenApps([]).total.value).toBe("0 apps");
  });

  it("clima: temperatura com a condição, sensação, umidade e vento; horário no rodapé", () => {
    expect(
      formatWeather({
        location: "Campinas",
        temp_c: 27.4,
        feels_like_c: 29.1,
        humidity: 58.4,
        wind_kph: 11.5,
        condition: "Parcialmente nublado",
        last_updated: "2026-12-26 14:30",
      })
    ).toEqual({
      title: "Clima · Campinas",
      rows: [
        { label: "Temperatura", value: "27,4°C", detail: "Parcialmente nublado" },
        { label: "Sensação térmica", value: "29,1°C" },
        { label: "Umidade", value: "58%" },
        { label: "Vento", value: "12 km/h" },
      ],
      total: { label: "Atualizado às", value: "14:30" },
    });
  });

  it("texto para o histórico do painel mantém um item por linha e o total", () => {
    expect(quickResultText(formatOpenApps(["Safari", "Terminal"]))).toBe(
      "Apps em execução\n• Safari\n• Terminal\nTotal: 2 apps"
    );
    expect(quickResultText(formatMemory(TELEMETRY))).toBe(
      "Memória RAM\nEm uso: 9,8 GB (61%)\nLivre: 6,2 GB (39%)\nTotal: 16,0 GB"
    );
  });
});
