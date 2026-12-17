import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { FloatingAvatar } from "./FloatingAvatar";

const startWindowDrag = vi.fn();

vi.mock("../utils/widgetWindow", async () => {
  const actual = await vi.importActual<typeof import("../utils/widgetWindow")>("../utils/widgetWindow");
  return { ...actual, startWindowDrag: () => startWindowDrag() };
});

const setup = () => {
  const onActivate = vi.fn();
  render(<FloatingAvatar avatarId="smartbot" mood="idle" onActivate={onActivate} />);
  return { onActivate, avatar: screen.getByRole("button", { name: /Abrir assistente/ }) };
};

describe("FloatingAvatar: arrastar entre telas", () => {
  beforeEach(() => startWindowDrag.mockClear());

  it("passa o arrasto ao sistema operacional depois de se mover além do limiar, e não abre a caixa", () => {
    const { avatar, onActivate } = setup();
    fireEvent.pointerDown(avatar, { button: 0, pointerId: 1, screenX: 100, screenY: 100 });
    fireEvent.pointerMove(avatar, { pointerId: 1, screenX: 140, screenY: 120 });
    fireEvent.pointerUp(avatar, { pointerId: 1, screenX: 140, screenY: 120 });
    fireEvent.click(avatar);
    expect(startWindowDrag).toHaveBeenCalledTimes(1);
    expect(onActivate).not.toHaveBeenCalled();
  });

  it("pede o arrasto uma única vez por gesto, mesmo com vários movimentos", () => {
    const { avatar } = setup();
    fireEvent.pointerDown(avatar, { button: 0, pointerId: 1, screenX: 0, screenY: 0 });
    for (let x = 10; x <= 100; x += 10) {
      fireEvent.pointerMove(avatar, { pointerId: 1, screenX: x, screenY: 0 });
    }
    expect(startWindowDrag).toHaveBeenCalledTimes(1);
  });

  it("um clique simples (movimento abaixo do limiar) abre e não inicia arrasto", () => {
    const { avatar, onActivate } = setup();
    fireEvent.pointerDown(avatar, { button: 0, pointerId: 1, screenX: 100, screenY: 100 });
    fireEvent.pointerMove(avatar, { pointerId: 1, screenX: 102, screenY: 101 });
    fireEvent.pointerUp(avatar, { pointerId: 1, screenX: 102, screenY: 101 });
    fireEvent.click(avatar);
    expect(startWindowDrag).not.toHaveBeenCalled();
    expect(onActivate).toHaveBeenCalledTimes(1);
  });

  it("depois de um arrasto, o clique seguinte volta a abrir normalmente", () => {
    const { avatar, onActivate } = setup();
    fireEvent.pointerDown(avatar, { button: 0, pointerId: 1, screenX: 0, screenY: 0 });
    fireEvent.pointerMove(avatar, { pointerId: 1, screenX: 50, screenY: 0 });
    fireEvent.click(avatar);
    fireEvent.pointerDown(avatar, { button: 0, pointerId: 2, screenX: 10, screenY: 10 });
    fireEvent.pointerUp(avatar, { pointerId: 2, screenX: 10, screenY: 10 });
    fireEvent.click(avatar);
    expect(onActivate).toHaveBeenCalledTimes(1);
  });

  it("botão do meio/direito não inicia arrasto", () => {
    const { avatar } = setup();
    fireEvent.pointerDown(avatar, { button: 2, pointerId: 1, screenX: 0, screenY: 0 });
    fireEvent.pointerMove(avatar, { pointerId: 1, screenX: 80, screenY: 0 });
    expect(startWindowDrag).not.toHaveBeenCalled();
  });
});
