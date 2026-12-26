import React, { useRef } from "react";
import { X } from "lucide-react";
import { AvatarStage } from "./AvatarStage";
import type { Activity, AvatarMood, PerformanceProfile } from "../types";
import { FLOATING_AVATAR_PX, startWindowDrag, WINDOW_SIZES } from "../utils/widgetWindow";

interface FloatingAvatarProps {
  avatarId: string;
  mood: AvatarMood;
  activity?: Activity | null;
  /** Selo curto sobre o avatar (ex.: "IA 34%" enquanto a IA baixa). */
  badge?: string;
  /** Clique (sem arrastar) no avatar. */
  onActivate: () => void;
  /** Botão "×" no canto do avatar; sem ele o botão não aparece. */
  onCloseAssistant?: () => void;
  qualityPreset?: PerformanceProfile;
  label?: string;
}

// Abaixo disso o gesto conta como clique, não como arrasto.
const DRAG_THRESHOLD_PX = 4;

interface PressState {
  pointerId: number;
  startX: number;
  startY: number;
}

/** Só o avatar, sem painel: clique abre/fecha a caixa rápida, arrastar move a janela pela tela. */
export const FloatingAvatar: React.FC<FloatingAvatarProps> = ({
  avatarId,
  mood,
  activity,
  badge,
  onActivate,
  onCloseAssistant,
  qualityPreset = "balanced",
  label = "Abrir assistente",
}) => {
  const pressRef = useRef<PressState | null>(null);
  const suppressClickRef = useRef(false);

  const onPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    suppressClickRef.current = false;
    pressRef.current = { pointerId: e.pointerId, startX: e.screenX, startY: e.screenY };
  };

  // Passou do limiar: o sistema assume o arrasto (move a janela, inclusive entre monitores). Ele engole o
  // "mouse up", então o clique que viria depois é descartado aqui.
  const onPointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const press = pressRef.current;
    if (!press || press.pointerId !== e.pointerId) return;
    if (Math.hypot(e.screenX - press.startX, e.screenY - press.startY) < DRAG_THRESHOLD_PX) return;
    pressRef.current = null;
    suppressClickRef.current = true;
    startWindowDrag();
  };

  const endPress = (e: React.PointerEvent<HTMLDivElement>) => {
    if (pressRef.current?.pointerId === e.pointerId) pressRef.current = null;
  };

  return (
    <div
      className="widget-floating"
      role="button"
      tabIndex={0}
      aria-label={label}
      title={`${label} · arraste para mover`}
      style={{ height: WINDOW_SIZES.avatar.height }}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={endPress}
      onPointerCancel={endPress}
      onClick={() => {
        if (suppressClickRef.current) {
          suppressClickRef.current = false;
          return;
        }
        onActivate();
      }}
      onKeyDown={(e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          onActivate();
        }
      }}
    >
      <AvatarStage
        avatarId={avatarId}
        mood={mood}
        activity={activity}
        compact
        size={FLOATING_AVATAR_PX}
        qualityPreset={qualityPreset}
      />
      {badge && (
        <span className="floating-badge" aria-live="polite">
          {badge}
        </span>
      )}
      {onCloseAssistant && (
        <button
          type="button"
          className="floating-close"
          aria-label="Fechar assistente"
          title="Fechar assistente"
          onPointerDown={(e) => e.stopPropagation()}
          onClick={(e) => {
            e.stopPropagation();
            onCloseAssistant();
          }}
          onKeyDown={(e) => e.stopPropagation()}
        >
          <X size={12} />
        </button>
      )}
    </div>
  );
};
