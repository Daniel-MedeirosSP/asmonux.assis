import { describe, expect, it } from "vitest";
import { formatSize, installDetail, installPercent, type InstallProgress } from "./modelInstall";

const MB = 1024 * 1024;
const progress = (over: Partial<InstallProgress>): InstallProgress => ({
  phase: "downloading",
  current_file: "Qwen2.5-1.5B-Instruct-Q4_K_M.gguf",
  downloaded_bytes: 0,
  total_bytes: 1_117_320_736,
  bytes_per_sec: 0,
  error: null,
  ...over,
});

describe("progresso do download da IA", () => {
  it("formata o tamanho do modelo", () => {
    expect(formatSize(1_117_320_736)).toBe("1,0 GB");
    expect(formatSize(300 * MB)).toBe("300 MB");
  });

  it("calcula a porcentagem e trava em 100% ao conferir", () => {
    expect(installPercent(progress({ downloaded_bytes: 1_117_320_736 / 4 }))).toBe(25);
    expect(installPercent(progress({ phase: "verifying" }))).toBe(100);
    expect(installPercent(progress({ total_bytes: 0 }))).toBe(0);
  });

  it("mostra baixado, velocidade e tempo restante", () => {
    expect(installDetail(progress({ downloaded_bytes: 412 * MB, bytes_per_sec: 12.3 * MB }))).toBe(
      "412 MB de 1.066 MB · 12,3 MB/s · falta ~53 s"
    );
    expect(installDetail(progress({ downloaded_bytes: 100 * MB, bytes_per_sec: 2 * MB }))).toBe(
      "100 MB de 1.066 MB · 2,0 MB/s · falta ~8 min"
    );
    // Sem velocidade medida ainda: só o quanto já veio.
    expect(installDetail(progress({ downloaded_bytes: 5 * MB }))).toBe("5 MB de 1.066 MB");
  });
});
