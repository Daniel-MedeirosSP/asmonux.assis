import { ACTIVITIES, AVATAR_MOODS, FIGHT_ACTIVITIES, isAvatarMood, type Activity, type AvatarMood } from "../types";

export type AvatarMotionStyle = "float" | "patrol" | "roll";

interface BaseAvatar {
  id: string;
  name: string;
  tagline: string;
  primaryColor: string;
  motionStyle?: AvatarMotionStyle;
  /** Rótulo customizado exibido na rotina de almoço (ex.: "atirando com a shotgun!"). */
  lunchLabel?: string;
  /** Verdadeiro quando o avatar foi importado pelo usuário em tempo de execução. */
  custom?: boolean;
}

/** Avatar desenhado em SVG no próprio componente (rosto reage ao humor). */
export interface VectorAvatarDefinition extends BaseAvatar {
  kind: "vector";
  secondaryColor: string;
  earStyle: "antenna" | "fox" | "cat" | "visor" | "sparkle";
}

/**
 * Skin baseada em imagens: uma por humor, transparente — WebP animado (loop renderizado no Blender)
 * ou PNG parado. Se houver os dois, vale o WebP.
 */
export interface SpriteAvatarDefinition extends BaseAvatar {
  kind: "sprite";
  sprites: Partial<Record<AvatarMood, string>>;
  /** Humores cuja imagem já é um loop animado (dispensa os quadros de piscar/falar). */
  animated: AvatarMood[];
  /** Loops das rotinas do dia (<rotina>.webp: coffee, lunch, dinner, water). */
  activities: Partial<Record<Activity, string>>;
  /** Quadros opcionais de animação: <humor>-blink.png (olhos fechados) e <humor>-talk.png (boca entreaberta). */
  blink: Partial<Record<AvatarMood, string>>;
  talk: Partial<Record<AvatarMood, string>>;
  fallbackMood: AvatarMood;
}

/** Papel de um clipe de animação embutido no .glb (usado nas moods e rotinas). */
export type AvatarClipRole = "walk" | "run" | "shoot" | "idle" | "thinking" | "talking" | "alert";

/** Avatar 3D em tempo real (.glb / glTF 2.0) renderizado via Three.js PBR com transparência. */
export interface Model3DAvatarDefinition extends BaseAvatar {
  kind: "model3d";
  modelUrl: string;
  thumbUrl?: string;
  cameraY?: number;
  cameraZ?: number;
  lookAtY?: number;
  /** Nome exato do clipe de cada papel; sem ele, o visualizador procura pelo nome (regex). */
  clipRoles?: Partial<Record<AvatarClipRole, string>>;
  /** Ignora os clipes embutidos (ex.: um único clipe de ragdoll que derrubaria o personagem). */
  ignoreClips?: boolean;
  /** Multiplicador de tamanho relativo após a normalização padrão de 1.80m (ex.: 0.33 = 1/3). */
  scale?: number;
}

/** Quadros de um humor: o principal e as variações usadas para piscar e falar. */
export interface SpriteFrames {
  base: string;
  blink?: string;
  talk?: string;
}

export type AvatarDefinition = VectorAvatarDefinition | SpriteAvatarDefinition | Model3DAvatarDefinition;

interface SkinManifest {
  id: string;
  name: string;
  tagline: string;
  primaryColor: string;
  fallbackMood?: string;
  motionStyle?: AvatarMotionStyle;
  lunchLabel?: string;
}

const VECTOR_AVATARS: VectorAvatarDefinition[] = [
  {
    kind: "vector",
    id: "smartbot",
    name: "SmartBot",
    tagline: "Assistente cibernético minimalista",
    primaryColor: "#3b82f6",
    secondaryColor: "#1d4ed8",
    earStyle: "antenna",
  },
  {
    kind: "vector",
    id: "kitsune",
    name: "Kitsune",
    tagline: "Guardiã ágil de pesquisa e síntese",
    primaryColor: "#f97316",
    secondaryColor: "#c2410c",
    earStyle: "fox",
  },
  {
    kind: "vector",
    id: "cybercat",
    name: "CyberCat",
    tagline: "Companheiro felino de baixa latência",
    primaryColor: "#a855f7",
    secondaryColor: "#7e22ce",
    earStyle: "cat",
  },
  {
    kind: "vector",
    id: "astrobuddy",
    name: "AstroBuddy",
    tagline: "Explorador espacial focado em sistemas",
    primaryColor: "#10b981",
    secondaryColor: "#047857",
    earStyle: "visor",
  },
  {
    kind: "vector",
    id: "sparkle",
    name: "Sparkle",
    tagline: "Assistente em coral com a estrela de brilho, no estilo do Claude",
    primaryColor: "#d97757",
    secondaryColor: "#f4a68a",
    earStyle: "sparkle",
  },
];

/** Personagens Doom em 3D real-time (WebGL PBR via Three.js, sem flip 2D). */
const BUILTIN_3D_AVATARS: Model3DAvatarDefinition[] = [
  {
    kind: "model3d",
    id: "doom-eternal",
    name: "Doom Eternal",
    tagline: "3D PBR em tempo real · anda em descanso · Super Shotgun no almoço",
    primaryColor: "#22c55e",
    modelUrl: "/models/doom/doom-eternal-slayer/model.glb",
    thumbUrl: "/models/doom/doom-eternal-slayer/thumb.png",
    motionStyle: "patrol",
    lunchLabel: "atirando com a shotgun!",
    cameraY: 0.98,
    cameraZ: 3.55,
    lookAtY: 0.92,
  },
  {
    kind: "model3d",
    id: "doom-classic",
    name: "Doom Classic",
    tagline: "3D retrô em tempo real · patrulha andando · shotgun no almoço",
    primaryColor: "#4ade80",
    modelUrl: "/models/doom/doom-slayer-classic/model.glb",
    thumbUrl: "/models/doom/doom-slayer-classic/thumb.png",
    motionStyle: "patrol",
    lunchLabel: "atirando com a shotgun!",
    cameraY: 0.98,
    cameraZ: 3.50,
    lookAtY: 0.92,
  },
  {
    kind: "model3d",
    id: "doom-voxel-verde",
    name: "Marine Verde",
    tagline: "Doom Voxel 3D em tempo real · anda em descanso · dispara no almoço",
    primaryColor: "#16a34a",
    modelUrl: "/models/doom/doom-voxel-marine-green/model.glb",
    thumbUrl: "/models/doom/doom-voxel-marine-green/thumb.png",
    motionStyle: "patrol",
    lunchLabel: "atirando com a shotgun!",
    cameraY: 0.98,
    cameraZ: 3.58,
    lookAtY: 0.92,
  },
  {
    kind: "model3d",
    id: "doom-voxel-comando",
    name: "Marine Comando",
    tagline: "Doom Voxel tático 3D em tempo real · patrulha andando · shotgun",
    primaryColor: "#f59e0b",
    modelUrl: "/models/doom/doom-voxel-marine-brown/model.glb",
    thumbUrl: "/models/doom/doom-voxel-marine-brown/thumb.png",
    motionStyle: "patrol",
    lunchLabel: "atirando com a shotgun!",
    cameraY: 0.98,
    cameraZ: 3.58,
    lookAtY: 0.92,
  },
  {
    kind: "model3d",
    id: "doom-voxel-crimson",
    name: "Marine Crimson",
    tagline: "Doom Voxel escarlate 3D em tempo real · anda em descanso · shotgun",
    primaryColor: "#ef4444",
    modelUrl: "/models/doom/doom-voxel-marine-red/model.glb",
    thumbUrl: "/models/doom/doom-voxel-marine-red/thumb.png",
    motionStyle: "patrol",
    lunchLabel: "atirando com a shotgun!",
    cameraY: 0.98,
    cameraZ: 3.58,
    lookAtY: 0.92,
  },
];

/**
 * Monta as skins de imagem a partir de `skins/<id>/skin.json` + `skins/<id>/<humor>.png`.
 * Recebe os módulos já resolvidos para poder ser testada sem o `import.meta.glob` do Vite.
 */
export function buildSpriteSkins(
  manifests: Record<string, SkinManifest>,
  images: Record<string, string>
): SpriteAvatarDefinition[] {
  const skins: SpriteAvatarDefinition[] = [];
  for (const [manifestPath, manifest] of Object.entries(manifests)) {
    const dir = manifestPath.slice(0, manifestPath.lastIndexOf("/") + 1);
    const sprites: Partial<Record<AvatarMood, string>> = {};
    const blink: Partial<Record<AvatarMood, string>> = {};
    const talk: Partial<Record<AvatarMood, string>> = {};
    const animated: AvatarMood[] = [];
    for (const mood of AVATAR_MOODS) {
      const loop = images[`${dir}${mood}.webp`];
      const url = loop ?? images[`${dir}${mood}.png`];
      if (!url) continue;
      sprites[mood] = url;
      if (loop) {
        animated.push(mood);
        continue;
      }
      const blinkUrl = images[`${dir}${mood}-blink.png`];
      const talkUrl = images[`${dir}${mood}-talk.png`];
      if (blinkUrl) blink[mood] = blinkUrl;
      if (talkUrl) talk[mood] = talkUrl;
    }
    const available = Object.keys(sprites) as AvatarMood[];
    if (available.length === 0) continue;
    const activities: Partial<Record<Activity, string>> = {};
    for (const activity of [...ACTIVITIES, ...FIGHT_ACTIVITIES]) {
      const url = images[`${dir}${activity}.webp`] ?? images[`${dir}${activity}.png`];
      if (url) activities[activity] = url;
    }

    const wanted = manifest.fallbackMood ?? "idle";
    const fallbackMood = isAvatarMood(wanted) && sprites[wanted] ? wanted : available[0];
    skins.push({
      kind: "sprite",
      id: manifest.id,
      name: manifest.name,
      tagline: manifest.tagline,
      primaryColor: manifest.primaryColor,
      motionStyle: manifest.motionStyle,
      lunchLabel: manifest.lunchLabel,
      sprites,
      animated,
      activities,
      blink,
      talk,
      fallbackMood,
    });
  }
  return skins.sort((a, b) => a.name.localeCompare(b.name));
}

const SPRITE_AVATARS = buildSpriteSkins(
  import.meta.glob<SkinManifest>("./skins/*/skin.json", { eager: true, import: "default" }),
  import.meta.glob<string>("./skins/*/*.{png,webp}", { eager: true, import: "default", query: "?url" })
);

/**
 * Avatares 3D importados de pacotes baixados (glTF convertido para .glb e otimizado: texturas de 1024 px).
 * Ficam em public/models/avatares-locais/ e NÃO fazem parte do repositório (ver .gitignore).
 * Os clipes mapeados são os que cada modelo traz; os sem clipes ficam parados com o movimento procedural.
 */
const LOCAL_3D_AVATARS: Model3DAvatarDefinition[] = [
  { kind: "model3d", id: "ai-robot", name: "AI Robot", tagline: "Robô 3D com rodas · desliza suavemente sem pular", primaryColor: "#38bdf8", modelUrl: "/models/avatares-locais/ai-robot/model.glb", thumbUrl: "/models/avatares-locais/ai-robot/thumb.png", motionStyle: "roll" },
  { kind: "model3d", id: "angel-paladin", name: "Paladino Anjo", tagline: "Paladino 3D · flutua em repouso", primaryColor: "#fde68a", modelUrl: "/models/avatares-locais/angel-paladin/model.glb", thumbUrl: "/models/avatares-locais/angel-paladin/thumb.png", motionStyle: "float" },
  { kind: "model3d", id: "centurion-mech", name: "Centurião Mech", tagline: "Mech 3D · parado com a animação do modelo", primaryColor: "#f97316", modelUrl: "/models/avatares-locais/centurion-mech/model.glb", thumbUrl: "/models/avatares-locais/centurion-mech/thumb.png", motionStyle: "float" },
  { kind: "model3d", id: "dark-elf-assassin", name: "Assassina Elfa", tagline: "Assassina 3D · parada, sem animação de combate", primaryColor: "#a78bfa", modelUrl: "/models/avatares-locais/dark-elf-assassin/model.glb", thumbUrl: "/models/avatares-locais/dark-elf-assassin/thumb.png", motionStyle: "float" },
  { kind: "model3d", id: "demon-lord-queen", name: "Rainha Demônio", tagline: "Rainha 3D · flutua em repouso", primaryColor: "#c026d3", modelUrl: "/models/avatares-locais/demon-lord-queen/model.glb", thumbUrl: "/models/avatares-locais/demon-lord-queen/thumb.png", motionStyle: "float" },
  { kind: "model3d", id: "doom-eternal-local", name: "Doom Eternal (importado)", tagline: "Doom 3D importado · parado (o clipe embutido é só de ragdoll)", primaryColor: "#22c55e", modelUrl: "/models/avatares-locais/doom-eternal-local/model.glb", thumbUrl: "/models/avatares-locais/doom-eternal-local/thumb.png", motionStyle: "float", ignoreClips: true },
  { kind: "model3d", id: "master-chief", name: "Master Chief", tagline: "Master Chief 3D · flutua em repouso (CC-BY-NC: uso não comercial)", primaryColor: "#3b82f6", modelUrl: "/models/avatares-locais/master-chief/model.glb", thumbUrl: "/models/avatares-locais/master-chief/thumb.png", motionStyle: "float" },
  {
    kind: "model3d",
    id: "red-character",
    name: "Personagem Vermelho",
    tagline: "Personagem 3D recriada com esqueleto · anda em repouso, dança no almoço, fala no jantar",
    primaryColor: "#f43f5e",
    modelUrl: "/models/avatares-locais/red-character/model.glb",
    thumbUrl: "/models/avatares-locais/red-character/thumb.png",
    motionStyle: "patrol",
    lunchLabel: "dançando!",
    clipRoles: { idle: "idle", walk: "walk", run: "run", shoot: "dance", talking: "talk", thinking: "talk", alert: "wave" },
  },
  { kind: "model3d", id: "robot", name: "Robô", tagline: "Robô 3D · parado com a animação do modelo", primaryColor: "#94a3b8", modelUrl: "/models/avatares-locais/robot/model.glb", thumbUrl: "/models/avatares-locais/robot/thumb.png", motionStyle: "float" },
  { kind: "model3d", id: "robot-wolf", name: "Robô Lobo", tagline: "Robô lobo 3D · flutua em repouso", primaryColor: "#a3a3a3", modelUrl: "/models/avatares-locais/robot-wolf/model.glb", thumbUrl: "/models/avatares-locais/robot-wolf/thumb.png", motionStyle: "float" },
  { kind: "model3d", id: "ronin-samurai", name: "Ronin Samurai", tagline: "Samurai 3D com espada · parado, sem animação de combate", primaryColor: "#f59e0b", modelUrl: "/models/avatares-locais/ronin-samurai/model.glb", thumbUrl: "/models/avatares-locais/ronin-samurai/thumb.png", motionStyle: "float" },
  { kind: "model3d", id: "skeleton-knight", name: "Cavaleiro Esqueleto", tagline: "Cavaleiro 3D com espada · parado, sem animação de combate", primaryColor: "#e2e8f0", modelUrl: "/models/avatares-locais/skeleton-knight/model.glb", thumbUrl: "/models/avatares-locais/skeleton-knight/thumb.png", motionStyle: "float" },
  {
    kind: "model3d",
    id: "starscream-arena",
    name: "Starscream (arena)",
    tagline: "Starscream 3D com clipes de arena · anda em repouso, tiro no almoço",
    primaryColor: "#facc15",
    modelUrl: "/models/avatares-locais/starscream-arena/model.glb",
    thumbUrl: "/models/avatares-locais/starscream-arena/thumb.png",
    motionStyle: "patrol",
    lunchLabel: "atirando!",
    clipRoles: {
      walk: "Starscream_Walk_Forward",
      idle: "Starscream_Idle",
      shoot: "Starscream_Range_1",
      alert: "FX_ANIM_Starscream_Attack3",
    },
  },
  { kind: "model3d", id: "toy-robot", name: "Robô de Brinquedo", tagline: "Robô de brinquedo 3D · flutua em repouso", primaryColor: "#fb923c", modelUrl: "/models/avatares-locais/toy-robot/model.glb", thumbUrl: "/models/avatares-locais/toy-robot/thumb.png", motionStyle: "float" },
  {
    kind: "model3d",
    id: "sparkle-3d",
    name: "Sparkle 3D",
    tagline: "Estrela de brilho coral em 3D · anda em repouso, acena no almoço, fala no jantar",
    primaryColor: "#d97757",
    modelUrl: "/models/avatares-locais/sparkle/model.glb",
    thumbUrl: "/models/avatares-locais/sparkle/thumb.png",
    motionStyle: "patrol",
    lunchLabel: "acenando!",
    clipRoles: { idle: "idle", walk: "walk", run: "walk", shoot: "wave", talking: "talk", thinking: "talk", alert: "wave" },
  },
  {
    kind: "model3d",
    id: "orange-character",
    name: "Personagem Laranja",
    tagline: "Personagem laranja 3D em blocos · criado no Blender",
    primaryColor: "#d77757",
    modelUrl: "/models/avatares-locais/orange-character/model.glb",
    thumbUrl: "/models/avatares-locais/orange-character/thumb.png",
    motionStyle: "float",
    scale: 1 / 3,
  },
  {
    kind: "model3d",
    id: "king-kai",
    name: "Senhor Kaioh",
    tagline: "Senhor Kaioh 3D · criado no Blender com antenas, óculos e emblema",
    primaryColor: "#3db8b3",
    modelUrl: "/models/avatares-locais/king-kai/model.glb",
    thumbUrl: "/models/avatares-locais/king-kai/thumb.png",
    motionStyle: "float",
  },
  {
    kind: "model3d",
    id: "dollyinho",
    name: "Dollyinho",
    tagline: "Dollyinho 3D rigado · braços animados em repouso, acena e conversa",
    primaryColor: "#16a34a",
    modelUrl: "/models/avatares-locais/dollyinho/model.glb",
    thumbUrl: "/models/avatares-locais/dollyinho/thumb.png",
    motionStyle: "patrol",
    lunchLabel: "acenando!",
    clipRoles: { idle: "idle", walk: "walk", run: "walk", shoot: "wave", talking: "talk", thinking: "talk", alert: "wave" },
  },
  {
    kind: "model3d",
    id: "baby-goku-ss4",
    name: "Baby Goku SS4",
    tagline: "Baby Goku SS4 3D rigado · braços animados em repouso, acena e conversa",
    primaryColor: "#ef4444",
    modelUrl: "/models/avatares-locais/baby-goku-ss4/model.glb",
    thumbUrl: "/models/avatares-locais/baby-goku-ss4/thumb.png",
    motionStyle: "patrol",
    lunchLabel: "acenando!",
    clipRoles: { idle: "idle", walk: "walk", run: "walk", shoot: "wave", talking: "talk", thinking: "talk", alert: "wave" },
  },
  {
    kind: "model3d",
    id: "minecraft-steve",
    name: "Steve (Minecraft)",
    tagline: "Steve 3D com camada externa · flutua em repouso",
    primaryColor: "#0ea5e9",
    modelUrl: "/models/avatares-locais/minecraft-steve/model.glb",
    thumbUrl: "/models/avatares-locais/minecraft-steve/thumb.png",
    motionStyle: "float",
  },
  {
    kind: "model3d",
    id: "fiat-uno-1998",
    name: "Fiat Uno 1998",
    tagline: "Fiat Uno 1998 em 3D · desliza suavemente pelas rodas",
    primaryColor: "#e2e8f0",
    modelUrl: "/models/avatares-locais/fiat-uno-1998/model.glb",
    thumbUrl: "/models/avatares-locais/fiat-uno-1998/thumb.png",
    motionStyle: "roll",
  },
  {
    kind: "model3d",
    id: "tung-tung-sahur",
    name: "Tung Tung Sahur",
    tagline: "Tung Tung Sahur 3D rigado · braços animados em repouso, acena e conversa",
    primaryColor: "#a16207",
    modelUrl: "/models/avatares-locais/tung-tung-sahur/model.glb",
    thumbUrl: "/models/avatares-locais/tung-tung-sahur/thumb.png",
    motionStyle: "patrol",
    lunchLabel: "acenando!",
    clipRoles: { idle: "idle", walk: "walk", run: "walk", shoot: "wave", talking: "talk", thinking: "talk", alert: "wave" },
  },
  {
    kind: "model3d",
    id: "patrick",
    name: "Patrick",
    tagline: "Patrick Estrela 3D rigado · braços animados em repouso, acena e conversa",
    primaryColor: "#f472b6",
    modelUrl: "/models/avatares-locais/patrick/model.glb",
    thumbUrl: "/models/avatares-locais/patrick/thumb.png",
    motionStyle: "patrol",
    lunchLabel: "acenando!",
    clipRoles: { idle: "idle", walk: "walk", run: "walk", shoot: "wave", talking: "talk", thinking: "talk", alert: "wave" },
  },
];

export const AVATAR_CATALOG: AvatarDefinition[] = [
  ...VECTOR_AVATARS,
  ...BUILTIN_3D_AVATARS,
  ...LOCAL_3D_AVATARS,
  ...SPRITE_AVATARS,
];

// Registro dinâmico para avatares importados pelo usuário (.glb 3D ou sprites WebP/PNG)
let customAvatarsRegistry: AvatarDefinition[] = [];

export function registerCustomAvatars(avatars: AvatarDefinition[]): void {
  customAvatarsRegistry = [...avatars];
}

export function getAllAvatars(): AvatarDefinition[] {
  return [...AVATAR_CATALOG, ...customAvatarsRegistry];
}

export function findAvatar(id: string): AvatarDefinition {
  const all = getAllAvatars();
  return all.find((a) => a.id === id) ?? AVATAR_CATALOG[0];
}

export function spriteFrames(avatar: SpriteAvatarDefinition, mood: AvatarMood): SpriteFrames {
  const m = avatar.sprites[mood] ? mood : avatar.fallbackMood;
  return { base: avatar.sprites[m]!, blink: avatar.blink[m], talk: avatar.talk[m] };
}

/** Loops de combate da skin (chi, kick, fight, dragon_ball); vazio nas que não são de lutadores. */
export function fightActivities(avatar: AvatarDefinition): Activity[] {
  if (avatar.kind === "model3d") return [...FIGHT_ACTIVITIES];
  return avatar.kind === "sprite" ? FIGHT_ACTIVITIES.filter((a) => avatar.activities[a]) : [];
}

/** Loop da rotina, se a skin tiver um (avatares vetoriais não têm rotinas). */
export function activitySprite(avatar: AvatarDefinition, activity: Activity | null | undefined): string | undefined {
  return avatar.kind === "sprite" && activity ? avatar.activities[activity] : undefined;
}

export function spriteFor(avatar: SpriteAvatarDefinition, mood: AvatarMood): string {
  return spriteFrames(avatar, mood).base;
}
