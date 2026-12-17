import { ACTIVITIES, AVATAR_MOODS, FIGHT_ACTIVITIES, isAvatarMood, type Activity, type AvatarMood } from "../types";

interface BaseAvatar {
  id: string;
  name: string;
  tagline: string;
  primaryColor: string;
}

/** Avatar desenhado em SVG no próprio componente (rosto reage ao humor). */
export interface VectorAvatarDefinition extends BaseAvatar {
  kind: "vector";
  secondaryColor: string;
  earStyle: "antenna" | "fox" | "cat" | "visor";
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

/** Quadros de um humor: o principal e as variações usadas para piscar e falar. */
export interface SpriteFrames {
  base: string;
  blink?: string;
  talk?: string;
}

export type AvatarDefinition = VectorAvatarDefinition | SpriteAvatarDefinition;

interface SkinManifest {
  id: string;
  name: string;
  tagline: string;
  primaryColor: string;
  fallbackMood?: string;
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

export const AVATAR_CATALOG: AvatarDefinition[] = [...VECTOR_AVATARS, ...SPRITE_AVATARS];

export function findAvatar(id: string): AvatarDefinition {
  return AVATAR_CATALOG.find((a) => a.id === id) ?? AVATAR_CATALOG[0];
}

export function spriteFrames(avatar: SpriteAvatarDefinition, mood: AvatarMood): SpriteFrames {
  const m = avatar.sprites[mood] ? mood : avatar.fallbackMood;
  return { base: avatar.sprites[m]!, blink: avatar.blink[m], talk: avatar.talk[m] };
}

/** Loops de combate da skin (chi, kick, fight, dragon_ball); vazio nas que não são de lutadores. */
export function fightActivities(avatar: AvatarDefinition): Activity[] {
  return avatar.kind === "sprite" ? FIGHT_ACTIVITIES.filter((a) => avatar.activities[a]) : [];
}

/** Loop da rotina, se a skin tiver um (avatares vetoriais não têm rotinas). */
export function activitySprite(avatar: AvatarDefinition, activity: Activity | null | undefined): string | undefined {
  return avatar.kind === "sprite" && activity ? avatar.activities[activity] : undefined;
}

export function spriteFor(avatar: SpriteAvatarDefinition, mood: AvatarMood): string {
  return spriteFrames(avatar, mood).base;
}
