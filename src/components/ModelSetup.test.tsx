import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { installBadge, ModelSetupCard, type ModelInstall } from "./ModelSetup";
import type { InstallProgress } from "../utils/modelInstall";

const MB = 1024 * 1024;
const status = {
  installed: false,
  llm_installed: false,
  stt_installed: false,
  size_bytes: 1_117_320_736,
  models: ["Qwen2.5-1.5B-Instruct", "NVIDIA Parakeet TDT 0.6B v3"],
  progress: null,
};
const install = (progress: Partial<InstallProgress> | null, over: Partial<ModelInstall> = {}): ModelInstall => ({
  status,
  progress: progress && {
    phase: "downloading",
    current_file: "encoder.int8.onnx",
    downloaded_bytes: 0,
    total_bytes: status.size_bytes,
    bytes_per_sec: 0,
    error: null,
    ...progress,
  },
  needsModel: true,
  start: vi.fn(),
  cancel: vi.fn(),
  ...over,
});

describe("cartão de instalação da IA", () => {
  it("oferece baixar quando o modelo não está instalado", () => {
    const state = install(null);
    render(<ModelSetupCard install={state} />);
    expect(screen.getByText("A IA local ainda não está instalada")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Baixar \(1,0 GB\)/ }));
    expect(state.start).toHaveBeenCalled();
  });

  it("mostra a barra de progresso e permite cancelar", () => {
    const state = install({ downloaded_bytes: 533 * MB, bytes_per_sec: 10 * MB });
    render(<ModelSetupCard install={state} />);
    expect(screen.getByText("Baixando a IA local · 50%")).toBeInTheDocument();
    expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "50");
    expect(screen.getByText(/533 MB de 1.066 MB · 10,0 MB\/s/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Cancelar download" }));
    expect(state.cancel).toHaveBeenCalled();
    expect(installBadge(state)).toBe("IA 50%");
  });

  it("mostra o erro e deixa tentar de novo", () => {
    const state = install({ phase: "failed", error: "Sem conexão para baixar o modelo: timeout" });
    render(<ModelSetupCard install={state} />);
    expect(screen.getByText("Sem conexão para baixar o modelo: timeout")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Tentar de novo/ }));
    expect(state.start).toHaveBeenCalled();
    expect(installBadge(state)).toBeUndefined();
  });

  it("quem já tem a IA de conversa vê só o download da voz", () => {
    const state = install(null, {
      status: { ...status, llm_installed: true, size_bytes: 670_576_784, models: ["NVIDIA Parakeet TDT 0.6B v3"] },
    });
    render(<ModelSetupCard install={state} />);
    expect(screen.getByText("O reconhecimento de voz ainda não está instalado")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Baixar \(640 MB\)/ })).toBeInTheDocument();
  });

  it("some quando o modelo já está instalado", () => {
    const { container } = render(<ModelSetupCard install={install(null, { needsModel: false })} />);
    expect(container).toBeEmptyDOMElement();
  });
});
