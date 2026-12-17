import {
  currentMonitor,
  getCurrentWindow,
  LogicalPosition,
  LogicalSize,
} from "@tauri-apps/api/window";

/**
 * "avatar": só o personagem flutuando (janela transparente);
 * "quick": avatar + caixa rápida (texto e botões mem/cpu/ar); "panel": o painel completo.
 */
export type WidgetMode = "avatar" | "quick" | "panel";

export interface Size {
  width: number;
  height: number;
}

export interface Rect extends Size {
  x: number;
  y: number;
}

/** Qual canto da janela fica parado quando ela muda de tamanho. */
export interface Anchor {
  right: boolean;
  bottom: boolean;
}

/** Avatar flutuante: 3x o avatar do cabeçalho (64 px). */
export const FLOATING_AVATAR_PX = 192;

export const WINDOW_SIZES: Record<WidgetMode, Size> = {
  // Folga para a sombra e a flutuação do sprite.
  avatar: { width: 208, height: 208 },
  // Altura inicial; a caixa rápida informa a altura real conforme o conteúdo.
  quick: { width: 208, height: 280 },
  panel: { width: 440, height: 680 },
};

const PANEL_MIN_SIZE: Size = { width: 320, height: 320 };
const DOCK_MARGIN = 24;

export function clampToArea(rect: Rect, area: Rect): Rect {
  const width = Math.min(rect.width, area.width);
  const height = Math.min(rect.height, area.height);
  return {
    x: Math.min(Math.max(rect.x, area.x), area.x + area.width - width),
    y: Math.min(Math.max(rect.y, area.y), area.y + area.height - height),
    width,
    height,
  };
}

/** Prende o canto mais perto das bordas da tela, para o painel abrir em direção ao centro. */
export function anchorFor(rect: Rect, area: Rect): Anchor {
  return {
    right: rect.x + rect.width / 2 > area.x + area.width / 2,
    bottom: rect.y + rect.height / 2 > area.y + area.height / 2,
  };
}

export function resizeAnchored(current: Rect, size: Size, anchor: Anchor, area: Rect): Rect {
  return clampToArea(
    {
      x: anchor.right ? current.x + current.width - size.width : current.x,
      y: anchor.bottom ? current.y + current.height - size.height : current.y,
      ...size,
    },
    area
  );
}

/** Posição inicial do avatar: canto inferior direito da área útil do monitor. */
export function dockedRect(size: Size, area: Rect, margin = DOCK_MARGIN): Rect {
  return clampToArea(
    {
      x: area.x + area.width - size.width - margin,
      y: area.y + area.height - size.height - margin,
      ...size,
    },
    area
  );
}

const UNBOUNDED_AREA: Rect = { x: -1e6, y: -1e6, width: 2e6, height: 2e6 };

// Canto preso ao sair do avatar; voltar usa o mesmo para o avatar retornar ao lugar.
let anchor: Anchor | null = null;
// Serializa os ajustes: cada um lê a geometria deixada pelo anterior.
let pending: Promise<void> = Promise.resolve();

function inTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

async function readGeometry() {
  const win = getCurrentWindow();
  const [scale, position, size, monitor] = await Promise.all([
    win.scaleFactor(),
    win.outerPosition(),
    win.outerSize(),
    currentMonitor(),
  ]);
  const pos = position.toLogical(scale);
  const dim = size.toLogical(scale);
  let area = UNBOUNDED_AREA;
  if (monitor) {
    const areaPos = monitor.workArea.position.toLogical(monitor.scaleFactor);
    const areaSize = monitor.workArea.size.toLogical(monitor.scaleFactor);
    area = { x: areaPos.x, y: areaPos.y, width: areaSize.width, height: areaSize.height };
  }
  return { win, current: { x: pos.x, y: pos.y, width: dim.width, height: dim.height }, area };
}

/**
 * Guarda o canto do avatar mais perto das bordas antes de abrir a caixa ou o painel.
 * Fora do Tauri devolve canto superior esquerdo (caixa abaixo do avatar).
 */
export async function captureAnchor(): Promise<Anchor> {
  const fallback: Anchor = { right: false, bottom: false };
  if (!inTauri()) return fallback;
  try {
    await pending;
    const { current, area } = await readGeometry();
    anchor = anchorFor(current, area);
    return anchor;
  } catch {
    return fallback;
  }
}

/** Redimensiona e posiciona a janela nativa para o modo. Fora do Tauri (testes, navegador) não faz nada. */
export function applyWindowMode(
  mode: WidgetMode,
  opts: { dock?: boolean; size?: Size } = {}
): Promise<void> {
  if (!inTauri()) return Promise.resolve();
  pending = pending.then(async () => {
    try {
      const { win, current, area } = await readGeometry();
      const size = opts.size ?? WINDOW_SIZES[mode];
      const target = opts.dock
        ? dockedRect(size, area)
        : resizeAnchored(current, size, anchor ?? anchorFor(current, area), area);
      const resizable = mode === "panel";
      // O tamanho mínimo do painel impediria a janela de encolher até o avatar.
      if (!resizable) await win.setMinSize(null);
      await win.setSize(new LogicalSize(target.width, target.height));
      await win.setPosition(new LogicalPosition(target.x, target.y));
      await win.setResizable(resizable);
      if (resizable) {
        await win.setMinSize(new LogicalSize(PANEL_MIN_SIZE.width, PANEL_MIN_SIZE.height));
      }
    } catch (err) {
      console.warn("[smartar] não foi possível ajustar a janela:", err);
    }
  });
  return pending;
}

/**
 * Entrega o arrasto ao sistema (NSWindow.performWindowDrag no macOS): ele cuida de vários monitores,
 * inclusive com escalas diferentes (Retina + Full HD), o que mover por coordenadas lógicas não faz.
 * Deve ser chamada durante um evento do mouse com o botão pressionado.
 */
export function startWindowDrag(): void {
  if (!inTauri()) return;
  getCurrentWindow()
    .startDragging()
    .catch(() => {});
}

/** Fecha o assistente (encerra o app). Fora do Tauri não faz nada. */
export function closeAssistant(): void {
  if (!inTauri()) return;
  getCurrentWindow()
    .close()
    .catch(() => {});
}
