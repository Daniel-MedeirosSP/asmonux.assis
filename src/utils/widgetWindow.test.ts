import { describe, expect, it } from "vitest";
import { anchorFor, clampToArea, dockedRect, resizeAnchored, WINDOW_SIZES } from "./widgetWindow";

const SCREEN = { x: 0, y: 25, width: 1440, height: 875 };

describe("geometria da janela do widget", () => {
  it("encaixa o avatar no canto inferior direito da área útil", () => {
    expect(dockedRect(WINDOW_SIZES.avatar, SCREEN)).toEqual({
      x: 1440 - 208 - 24,
      y: 25 + 875 - 208 - 24,
      width: 208,
      height: 208,
    });
  });

  it("abre o painel para dentro da tela mantendo o canto do avatar", () => {
    const avatar = dockedRect(WINDOW_SIZES.avatar, SCREEN);
    const anchor = anchorFor(avatar, SCREEN);
    expect(anchor).toEqual({ right: true, bottom: true });

    const panel = resizeAnchored(avatar, WINDOW_SIZES.panel, anchor, SCREEN);
    expect(panel.x + panel.width).toBe(avatar.x + avatar.width);
    expect(panel.y + panel.height).toBe(avatar.y + avatar.height);

    // Recolher com o mesmo canto devolve o avatar ao lugar de origem.
    expect(resizeAnchored(panel, WINDOW_SIZES.avatar, anchor, SCREEN)).toEqual(avatar);
  });

  it("avatar no canto superior esquerdo abre o painel para baixo e para a direita", () => {
    const avatar = { x: 10, y: 40, ...WINDOW_SIZES.avatar };
    const anchor = anchorFor(avatar, SCREEN);
    expect(anchor).toEqual({ right: false, bottom: false });
    const panel = resizeAnchored(avatar, WINDOW_SIZES.panel, anchor, SCREEN);
    expect(panel).toMatchObject({ x: 10, y: 40 });
  });

  it("nunca deixa a janela sair da área útil", () => {
    expect(clampToArea({ x: 1400, y: 880, width: 440, height: 680 }, SCREEN)).toEqual({
      x: 1440 - 440,
      y: 25 + 875 - 680,
      width: 440,
      height: 680,
    });
    expect(clampToArea({ x: 0, y: 0, width: 440, height: 2000 }, SCREEN).height).toBe(875);
  });
});
