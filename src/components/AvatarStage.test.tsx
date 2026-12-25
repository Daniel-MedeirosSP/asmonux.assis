import { afterEach, describe, expect, it, vi } from "vitest";
import { act, render, screen } from "@testing-library/react";
import { AvatarStage, TRAIN_EVERY_MS, TRAIN_FOR_MS } from "./AvatarStage";

describe("AvatarStage: estado trabalhando", () => {
  it("mostra o loop 'working' da skin enquanto processa (thinking), mesmo sem rotina do horário", () => {
    render(<AvatarStage avatarId="zefiro" mood="thinking" activity={null} />);
    const stage = screen.getByTestId("avatar-stage");
    expect(stage).toHaveAttribute("data-activity", "working");
    expect(stage.querySelector("img")?.getAttribute("src")).toMatch(/working.*\.webp/);
    expect(stage).toHaveAttribute("aria-label", "Avatar Zéfiro - trabalhando");
  });

  it("o trabalho vale mais que a rotina do horário (café) enquanto processa", () => {
    render(<AvatarStage avatarId="zefiro" mood="thinking" activity="coffee" />);
    expect(screen.getByTestId("avatar-stage")).toHaveAttribute("data-activity", "working");
  });

  it("volta à rotina do horário quando termina de processar", () => {
    render(<AvatarStage avatarId="zefiro" mood="idle" activity="coffee" />);
    expect(screen.getByTestId("avatar-stage")).toHaveAttribute("data-activity", "coffee");
  });

  it("avatar vetorial, sem loops, continua mostrando o rosto de 'pensando'", () => {
    render(<AvatarStage avatarId="smartbot" mood="thinking" activity={null} />);
    const stage = screen.getByTestId("avatar-stage");
    expect(stage).not.toHaveAttribute("data-activity");
    expect(stage).toHaveAttribute("aria-label", "Avatar SmartBot - Processando...");
  });
});

describe("AvatarStage: treino de lutadores", () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("skin de lutador em repouso, sem rotina, treina sozinha depois de um tempo e volta ao normal", () => {
    vi.useFakeTimers();
    // Sorteio fixo: espera mínima e primeira atividade da lista (chi).
    vi.spyOn(Math, "random").mockReturnValue(0);
    render(<AvatarStage avatarId="solar" mood="idle" activity={null} />);
    const stage = screen.getByTestId("avatar-stage");
    expect(stage).not.toHaveAttribute("data-activity");
    act(() => {
      vi.advanceTimersByTime(TRAIN_EVERY_MS[0] + 10);
    });
    expect(stage.getAttribute("data-activity")).toMatch(/^(chi|kick|fight|dragon_ball)$/);
    expect(stage.querySelector("img")?.getAttribute("src")).toMatch(/(chi|kick|fight|dragon_ball).*\.webp/);
    act(() => {
      vi.advanceTimersByTime(TRAIN_FOR_MS + 10);
    });
    expect(stage).not.toHaveAttribute("data-activity");
  });

  it("skin sem loops de combate (Zéfiro) nunca treina", () => {
    vi.useFakeTimers();
    render(<AvatarStage avatarId="zefiro" mood="idle" activity={null} />);
    act(() => {
      vi.advanceTimersByTime(60_000);
    });
    expect(screen.getByTestId("avatar-stage")).not.toHaveAttribute("data-activity");
  });
});

describe("AvatarStage: avatares Doom 3D reais (descanso andando + almoço atirando com shotgun)", () => {
  it("em descanso, Doom Eternal renderiza em 3D (model3d) em patrulha andando", () => {
    render(<AvatarStage avatarId="doom-eternal" mood="idle" activity={null} />);
    const stage = screen.getByTestId("avatar-stage");
    expect(stage).toHaveAttribute("data-kind", "model3d");
    expect(stage).toHaveAttribute("data-motion", "patrol");
    expect(stage).toHaveAttribute("aria-label", "Avatar Doom Eternal - Andando");
  });

  it("na hora do almoço, Doom Eternal dispara a Super Shotgun em 3D", () => {
    render(<AvatarStage avatarId="doom-eternal" mood="idle" activity="lunch" />);
    const stage = screen.getByTestId("avatar-stage");
    expect(stage).toHaveAttribute("data-kind", "model3d");
    expect(stage).toHaveAttribute("data-activity", "lunch");
    expect(stage).toHaveAttribute("data-combat", "shoot");
    expect(stage).toHaveAttribute("aria-label", "Avatar Doom Eternal - atirando com a shotgun!");
  });

  it("com staticThumb, exibe a miniatura sem abrir contexto WebGL na lista", () => {
    render(<AvatarStage avatarId="doom-eternal" mood="smile" compact staticThumb />);
    const stage = screen.getByTestId("avatar-stage");
    expect(stage.querySelector("img")?.getAttribute("src")).toMatch(/thumb\.png$/);
  });
});
