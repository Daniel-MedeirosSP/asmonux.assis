import React, { useEffect, useState } from "react";
import {
  activitySprite,
  findAvatar,
  fightActivities,
  spriteFrames,
  type SpriteFrames,
  type VectorAvatarDefinition,
} from "../avatars/catalog";
import type { Activity, AvatarMood, PerformanceProfile } from "../types";
import { ACTIVITY_LABELS } from "../utils/dailyRoutine";
import { GlbAvatarViewport } from "./GlbAvatarViewport";

export const BLINK_MS = 140;
const FIDGETS = ["peek", "wiggle"] as const;
type Fidget = (typeof FIDGETS)[number];
const FIDGET_MS = 900;

/** Pisca a cada 2,5-5,5 s; uma em cada cinco vezes emenda uma segunda piscada. */
function useBlink(): boolean {
  const [blinking, setBlinking] = useState(false);
  useEffect(() => {
    let timer: number;
    const schedule = (gap: number) => {
      timer = window.setTimeout(() => {
        setBlinking(true);
        timer = window.setTimeout(() => {
          setBlinking(false);
          schedule(Math.random() < 0.2 ? 260 : 2500 + Math.random() * 3000);
        }, BLINK_MS);
      }, gap);
    };
    schedule(2500 + Math.random() * 3000);
    return () => window.clearTimeout(timer);
  }, []);
  return blinking;
}

/** Enquanto fala, abre e fecha a boca num ritmo irregular (110-200 ms), como sílabas. */
function useTalking(active: boolean): boolean {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    if (!active) {
      setOpen(false);
      return;
    }
    let timer: number;
    const step = () => {
      setOpen((o) => !o);
      timer = window.setTimeout(step, 110 + Math.random() * 90);
    };
    timer = window.setTimeout(step, 110 + Math.random() * 90);
    return () => window.clearTimeout(timer);
  }, [active]);
  return open;
}

/** À toa, faz um gesto (pulinho, espiada ou balanço) a cada 7-12 s. */
function useFidget(active: boolean): Fidget | null {
  const [fidget, setFidget] = useState<Fidget | null>(null);
  useEffect(() => {
    if (!active) {
      setFidget(null);
      return;
    }
    let timer: number;
    const schedule = () => {
      timer = window.setTimeout(() => {
        setFidget(FIDGETS[Math.floor(Math.random() * FIDGETS.length)]);
        timer = window.setTimeout(() => {
          setFidget(null);
          schedule();
        }, FIDGET_MS);
      }, 7000 + Math.random() * 5000);
    };
    schedule();
    return () => window.clearTimeout(timer);
  }, [active]);
  return fidget;
}

export const TRAIN_EVERY_MS = [12000, 20000] as const;
export const TRAIN_FOR_MS = 6000;

/** Skin de lutador em repouso: de vez em quando treina (chi, chutes, socos, esferas do dragão) por alguns segundos. */
function useTraining(options: Activity[], active: boolean): Activity | null {
  const [training, setTraining] = useState<Activity | null>(null);
  const key = options.join(",");
  useEffect(() => {
    if (!active || options.length === 0) {
      setTraining(null);
      return;
    }
    let timer: number;
    const schedule = () => {
      const [min, max] = TRAIN_EVERY_MS;
      timer = window.setTimeout(() => {
        setTraining(options[Math.floor(Math.random() * options.length)]);
        timer = window.setTimeout(() => {
          setTraining(null);
          schedule();
        }, TRAIN_FOR_MS);
      }, min + Math.random() * (max - min));
    };
    schedule();
    return () => window.clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, key]);
  return training;
}

interface AvatarStageProps {
  avatarId: string;
  mood: AvatarMood;
  compact?: boolean;
  /** Lado do avatar em px; padrão 64 (compacto) ou 88. */
  size?: number;
  /**
   * Rotina do horário; aparece só em repouso (pronto/sorrindo), reações têm prioridade.
   * Processando ("thinking"), mostra o loop "working" da skin, se ela tiver um.
   */
  activity?: Activity | null;
  /** Em listas de miniaturas, mostra o thumb estático para modelos 3D (evita múltiplos contextos WebGL). */
  staticThumb?: boolean;
  /** Permite arrastar para girar modelos 3D em 360° no preview. */
  interactive3d?: boolean;
  /** Perfil de renderização 3D (performance / balanced / quality). */
  qualityPreset?: PerformanceProfile;
  onClick?: () => void;
}

const RESTING_MOODS: AvatarMood[] = ["idle", "smile"];

const MOOD_LABELS: Record<AvatarMood, string> = {
  idle: "Pronto",
  listening: "Ouvindo...",
  thinking: "Processando...",
  speaking: "Falando...",
  smile: "Sorrindo",
  cry: "Chorando",
  angry: "Com raiva",
  nauseous: "Enjoado",
  flu: "Gripado",
  migraine: "Enxaqueca",
};

export const AvatarStage: React.FC<AvatarStageProps> = ({
  avatarId,
  mood,
  compact = false,
  size: sizeProp,
  activity,
  staticThumb = false,
  interactive3d = false,
  qualityPreset = "balanced",
  onClick,
}) => {
  const avatar = findAvatar(avatarId);
  const size = sizeProp ?? (compact ? 64 : 88);
  const training = useTraining(fightActivities(avatar), mood === "idle" && !activity);
  const shown: Activity | null | undefined = mood === "thinking" ? "working" : activity ?? training;
  const routine =
    mood === "thinking" || RESTING_MOODS.includes(mood) ? activitySprite(avatar, shown) : undefined;
  const isModel3d = avatar.kind === "model3d";
  const effectiveActivity = routine || isModel3d ? shown ?? undefined : undefined;
  const isShooting =
    (effectiveActivity === "lunch" && Boolean(avatar.lunchLabel)) ||
    (avatar.motionStyle === "patrol" && (effectiveActivity === "fight" || effectiveActivity === "dragon_ball"));
  const blinking = useBlink();
  const mouthOpen = useTalking(mood === "speaking");
  const fidget = useFidget(mood === "idle" && !routine && avatar.motionStyle !== "patrol");
  const baseLabel =
    effectiveActivity === "lunch" && avatar.lunchLabel
      ? avatar.lunchLabel
      : routine && shown
      ? ACTIVITY_LABELS[shown]
      : isModel3d && shown
      ? ACTIVITY_LABELS[shown]
      : avatar.motionStyle === "patrol" && RESTING_MOODS.includes(mood)
      ? "Andando"
      : MOOD_LABELS[mood];
  const label = baseLabel;

  const onKeyDown = onClick
    ? (e: React.KeyboardEvent) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          onClick();
        }
      }
    : undefined;

  return (
    <div
      className={`avatar-stage mood-${mood} ${compact ? "compact" : ""}`}
      onClick={onClick}
      onKeyDown={onKeyDown}
      role={onClick ? "button" : "img"}
      tabIndex={onClick ? 0 : undefined}
      aria-label={`Avatar ${avatar.name} - ${label}`}
      data-testid="avatar-stage"
      data-mood={mood}
      data-avatar={avatar.id}
      data-kind={avatar.kind}
      data-blink={blinking}
      data-talk={mouthOpen}
      data-fidget={fidget ?? undefined}
      data-activity={routine ? shown ?? undefined : isModel3d && shown ? shown : undefined}
      data-motion={avatar.motionStyle ?? undefined}
      data-combat={isShooting ? "shoot" : undefined}
    >
      {/* Remonta a cada humor/rotina: entra com um "pop" e emenda o movimento contínuo. */}
      <div key={isModel3d ? avatar.id : routine ? shown : mood} className="avatar-motion" style={{ width: size, height: size }}>
        {isModel3d ? (
          staticThumb && avatar.thumbUrl ? (
            <img
              src={avatar.thumbUrl}
              width={size}
              height={size}
              alt=""
              draggable={false}
              className="avatar-svg avatar-sprite"
            />
          ) : (
            <GlbAvatarViewport
              avatar={avatar}
              mood={mood}
              activity={shown}
              size={size}
              interactive={interactive3d}
              qualityPreset={qualityPreset}
            />
          )
        ) : routine ? (
          <img
            src={routine}
            width={size}
            height={size}
            alt=""
            draggable={false}
            className="avatar-svg avatar-sprite"
          />
        ) : avatar.kind === "sprite" ? (
          <SpriteFace
            frames={spriteFrames(avatar, mood)}
            blinking={blinking}
            mouthOpen={mouthOpen}
            size={size}
          />
        ) : (
          <VectorFace avatar={avatar} mood={mood} size={size} mouthOpen={mouthOpen} />
        )}
      </div>
      {!compact && <span className="mood-badge">{label}</span>}
    </div>
  );
};

/** Quadros empilhados e já carregados: trocar de quadro é só mudar qual está visível, sem piscar a imagem. */
const SpriteFace: React.FC<{
  frames: SpriteFrames;
  blinking: boolean;
  mouthOpen: boolean;
  size: number;
}> = ({ frames, blinking, mouthOpen, size }) => {
  const active = blinking && frames.blink ? "blink" : mouthOpen && frames.talk ? "talk" : "base";
  const layers = [
    ["base", frames.base],
    ["blink", frames.blink],
    ["talk", frames.talk],
  ] as const;
  return (
    <span className="avatar-frames" style={{ width: size, height: size }}>
      {layers.map(([name, src]) =>
        src ? (
          <img
            key={name}
            src={src}
            width={size}
            height={size}
            alt=""
            draggable={false}
            className={`avatar-svg avatar-sprite ${active === name ? "on" : ""}`}
          />
        ) : null
      )}
    </span>
  );
};

const VectorFace: React.FC<{
  avatar: VectorAvatarDefinition;
  mood: AvatarMood;
  size: number;
  mouthOpen: boolean;
}> = ({ avatar, mood, size, mouthOpen }) => {
  const faceFill =
    mood === "nauseous"
      ? "#84cc16"
      : mood === "angry"
      ? "#ef4444"
      : mood === "flu"
      ? "#fda4af"
      : avatar.primaryColor;

  return (
      <svg
        aria-hidden="true"
        width={size}
        height={size}
        viewBox="0 0 120 120"
        xmlns="http://www.w3.org/2000/svg"
        className="avatar-svg"
      >
        {/* Ears / Accessories */}
        {avatar.earStyle === "antenna" && (
          <>
            <line x1="60" y1="12" x2="60" y2="26" stroke={avatar.secondaryColor} strokeWidth="4" />
            <circle cx="60" cy="10" r="5" fill="#fbbf24" />
          </>
        )}
        {avatar.earStyle === "fox" && (
          <>
            <polygon points="22,42 32,12 50,32" fill={avatar.secondaryColor} />
            <polygon points="98,42 88,12 70,32" fill={avatar.secondaryColor} />
          </>
        )}
        {avatar.earStyle === "cat" && (
          <>
            <polygon points="24,44 28,16 48,34" fill={avatar.secondaryColor} />
            <polygon points="96,44 92,16 72,34" fill={avatar.secondaryColor} />
          </>
        )}
        {avatar.earStyle === "visor" && (
          <circle cx="60" cy="64" r="46" fill="none" stroke="#cbd5e1" strokeWidth="4" opacity="0.7" />
        )}
        {avatar.earStyle === "sparkle" && (
          <>
            <polygon points="60,2 64,11 73,15 64,19 60,28 56,19 47,15 56,11" fill={avatar.secondaryColor} />
            <polygon points="104,22 106,27 111,29 106,31 104,36 102,31 97,29 102,27" fill={avatar.secondaryColor} />
            <polygon points="16,22 18,27 23,29 18,31 16,36 14,31 9,29 14,27" fill={avatar.secondaryColor} />
          </>
        )}

        {/* Head */}
        <rect x="20" y="24" width="80" height="76" rx="28" fill={faceFill} />
        <rect x="28" y="34" width="64" height="54" rx="20" fill="#0f172a" opacity="0.88" />

        {/* Eyes */}
        {mood === "smile" && (
          <>
            <path d="M 38 56 Q 45 48 52 56" stroke="#38bdf8" strokeWidth="4" fill="none" strokeLinecap="round" />
            <path d="M 68 56 Q 75 48 82 56" stroke="#38bdf8" strokeWidth="4" fill="none" strokeLinecap="round" />
          </>
        )}
        {mood === "cry" && (
          <>
            <line x1="38" y1="53" x2="50" y2="57" stroke="#93c5fd" strokeWidth="3.5" strokeLinecap="round" />
            <line x1="82" y1="53" x2="70" y2="57" stroke="#93c5fd" strokeWidth="3.5" strokeLinecap="round" />
            <path d="M 43 60 C 40 68, 46 68, 43 74" stroke="#60a5fa" strokeWidth="3" fill="none" />
            <path d="M 77 60 C 74 68, 80 68, 77 74" stroke="#60a5fa" strokeWidth="3" fill="none" />
          </>
        )}
        {mood === "angry" && (
          <>
            <line x1="37" y1="49" x2="52" y2="55" stroke="#fca5a5" strokeWidth="4" strokeLinecap="round" />
            <line x1="83" y1="49" x2="68" y2="55" stroke="#fca5a5" strokeWidth="4" strokeLinecap="round" />
            <g className="avatar-eyes">
              <circle cx="45" cy="58" r="4" fill="#ef4444" />
              <circle cx="75" cy="58" r="4" fill="#ef4444" />
            </g>
          </>
        )}
        {mood === "nauseous" && (
          <>
            <path d="M 38 56 L 50 52 L 38 48" stroke="#bef264" strokeWidth="3" fill="none" />
            <path d="M 82 56 L 70 52 L 82 48" stroke="#bef264" strokeWidth="3" fill="none" />
          </>
        )}
        {mood === "flu" && (
          <>
            <line x1="38" y1="55" x2="51" y2="55" stroke="#fecdd3" strokeWidth="3.5" strokeLinecap="round" />
            <line x1="69" y1="55" x2="82" y2="55" stroke="#fecdd3" strokeWidth="3.5" strokeLinecap="round" />
            {/* Thermometer */}
            <line x1="76" y1="73" x2="96" y2="63" stroke="#e2e8f0" strokeWidth="4" strokeLinecap="round" />
            <circle cx="97" cy="62" r="3.5" fill="#ef4444" />
          </>
        )}
        {mood === "migraine" && (
          <>
            <line x1="39" y1="51" x2="49" y2="59" stroke="#fde047" strokeWidth="3.5" />
            <line x1="49" y1="51" x2="39" y2="59" stroke="#fde047" strokeWidth="3.5" />
            <line x1="71" y1="51" x2="81" y2="59" stroke="#fde047" strokeWidth="3.5" />
            <line x1="81" y1="51" x2="71" y2="59" stroke="#fde047" strokeWidth="3.5" />
            {/* Pain lightning bolts */}
            <polyline points="14,34 23,38 18,44 26,48" fill="none" stroke="#facc15" strokeWidth="2.5" />
            <polyline points="106,34 97,38 102,44 94,48" fill="none" stroke="#facc15" strokeWidth="2.5" />
          </>
        )}
        {["idle", "listening", "thinking", "speaking"].includes(mood) && (
          <g className="avatar-eyes">
            <circle cx="45" cy="55" r="5" fill="#38bdf8" />
            <circle cx="75" cy="55" r="5" fill="#38bdf8" />
          </g>
        )}

        {/* Mouth */}
        {mood === "smile" && (
          <path d="M 46 70 Q 60 82 74 70" stroke="#38bdf8" strokeWidth="3.5" fill="none" strokeLinecap="round" />
        )}
        {(mood === "cry" || mood === "angry" || mood === "migraine") && (
          <path d="M 46 77 Q 60 68 74 77" stroke="#f8fafc" strokeWidth="3.5" fill="none" strokeLinecap="round" />
        )}
        {mood === "nauseous" && (
          <path d="M 44 74 Q 52 69 60 74 Q 68 79 76 74" stroke="#bef264" strokeWidth="3.5" fill="none" strokeLinecap="round" />
        )}
        {mood === "flu" && (
          <ellipse cx="60" cy="74" rx="7" ry="4" fill="#fb7185" />
        )}
        {mood === "speaking" && (
          <ellipse cx="60" cy="74" rx="9" ry={mouthOpen ? 7 : 2.5} fill="#38bdf8" />
        )}
        {["idle", "listening", "thinking"].includes(mood) && (
          <line x1="48" y1="73" x2="72" y2="73" stroke="#94a3b8" strokeWidth="3.5" strokeLinecap="round" />
        )}
      </svg>
  );
};
