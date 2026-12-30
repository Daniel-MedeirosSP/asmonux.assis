import { describe, expect, it } from "vitest";
import {
  activitySprite,
  AVATAR_CATALOG,
  buildSpriteSkins,
  findAvatar,
  fightActivities,
  spriteFor,
  spriteFrames,
  type Model3DAvatarDefinition,
} from "./catalog";
import { ACTIVITIES, AVATAR_MOODS, FIGHT_ACTIVITIES } from "../types";

describe("catálogo de skins", () => {
  it("monta uma skin de imagem a partir do manifesto e dos PNGs por humor", () => {
    const [skin] = buildSpriteSkins(
      { "./skins/demo/skin.json": { id: "demo", name: "Demo", tagline: "t", primaryColor: "#000" } },
      {
        "./skins/demo/idle.png": "/idle.png",
        "./skins/demo/angry.png": "/angry.png",
        "./skins/outra/smile.png": "/nao-e-desta-skin.png",
      }
    );
    expect(skin.kind).toBe("sprite");
    expect(skin.sprites).toEqual({ idle: "/idle.png", angry: "/angry.png" });
    expect(spriteFor(skin, "angry")).toBe("/angry.png");
    expect(spriteFor(skin, "migraine")).toBe("/idle.png");
  });

  it("carrega os quadros de piscar e falar e usa os do humor reserva", () => {
    const [skin] = buildSpriteSkins(
      { "./skins/demo/skin.json": { id: "demo", name: "Demo", tagline: "t", primaryColor: "#000" } },
      {
        "./skins/demo/idle.png": "/idle.png",
        "./skins/demo/idle-blink.png": "/idle-blink.png",
        "./skins/demo/speaking.png": "/speaking.png",
        "./skins/demo/speaking-talk.png": "/speaking-talk.png",
        // Quadro de um humor sem imagem principal é ignorado.
        "./skins/demo/cry-blink.png": "/cry-blink.png",
      }
    );
    expect(skin.blink).toEqual({ idle: "/idle-blink.png" });
    expect(skin.talk).toEqual({ speaking: "/speaking-talk.png" });
    expect(spriteFrames(skin, "speaking")).toEqual({ base: "/speaking.png", talk: "/speaking-talk.png" });
    expect(spriteFrames(skin, "cry")).toEqual({ base: "/idle.png", blink: "/idle-blink.png" });
  });

  it("prefere o loop WebP animado ao PNG parado do mesmo humor", () => {
    const [skin] = buildSpriteSkins(
      { "./skins/demo/skin.json": { id: "demo", name: "Demo", tagline: "t", primaryColor: "#000" } },
      {
        "./skins/demo/idle.png": "/idle.png",
        "./skins/demo/idle.webp": "/idle.webp",
        "./skins/demo/idle-blink.png": "/idle-blink.png",
        "./skins/demo/cry.png": "/cry.png",
      }
    );
    expect(skin.sprites).toEqual({ idle: "/idle.webp", cry: "/cry.png" });
    expect(skin.animated).toEqual(["idle"]);
    // O loop já pisca sozinho: não empilha o quadro de piscar por cima.
    expect(spriteFrames(skin, "idle")).toEqual({ base: "/idle.webp" });
  });

  it("carrega os loops das rotinas do dia quando a skin tem", () => {
    const [skin] = buildSpriteSkins(
      { "./skins/demo/skin.json": { id: "demo", name: "Demo", tagline: "t", primaryColor: "#000" } },
      {
        "./skins/demo/idle.webp": "/idle.webp",
        "./skins/demo/coffee.webp": "/coffee.webp",
        "./skins/demo/water.png": "/water.png",
      }
    );
    expect(skin.activities).toEqual({ coffee: "/coffee.webp", water: "/water.png" });
    expect(activitySprite(skin, "coffee")).toBe("/coffee.webp");
    expect(activitySprite(skin, "lunch")).toBeUndefined();
    expect(activitySprite(findAvatar("smartbot"), "coffee")).toBeUndefined();
  });

  it("ignora skins sem nenhuma imagem e corrige fallbackMood inexistente", () => {
    const skins = buildSpriteSkins(
      {
        "./skins/vazia/skin.json": { id: "vazia", name: "Vazia", tagline: "", primaryColor: "#000" },
        "./skins/so-cry/skin.json": {
          id: "so-cry",
          name: "Só Cry",
          tagline: "",
          primaryColor: "#000",
          fallbackMood: "dancando",
        },
      },
      { "./skins/so-cry/cry.png": "/cry.png" }
    );
    expect(skins.map((s) => s.id)).toEqual(["so-cry"]);
    expect(skins[0].fallbackMood).toBe("cry");
  });

  it("inclui a skin Zéfiro renderizada no Blender com todos os humores", () => {
    const zefiro = findAvatar("zefiro");
    expect(zefiro.kind).toBe("sprite");
    if (zefiro.kind !== "sprite") return;
    expect(Object.keys(zefiro.sprites).sort()).toEqual(
      ["angry", "cry", "flu", "idle", "listening", "migraine", "nauseous", "smile", "speaking", "thinking"]
    );
    // Zéfiro 3D: todo humor é um loop WebP animado (piscar, túnica, fala) renderizado no Blender.
    expect([...zefiro.animated].sort()).toEqual(Object.keys(zefiro.sprites).sort());
    expect(Object.values(zefiro.sprites).every((url) => /\.webp/.test(url!))).toBe(true);
    // Rotinas do dia (café, almoço, jantar, água) e "working", mostrado enquanto o assistente processa.
    expect(Object.keys(zefiro.activities).sort()).toEqual(["coffee", "dinner", "lunch", "water", "working"]);
  });

  it("toda skin 3D do acervo tem todos os humores e as rotinas, inclusive o loop de trabalho", () => {
    const skins = AVATAR_CATALOG.filter((a) => a.kind === "sprite");
    expect(skins.map((s) => s.id).sort()).toEqual([
      "androide",
      "bento",
      "calavera",
      "morango",
      "orko",
      "principe",
      "solar",
      "zefiro",
    ]);
    const fighters = ["androide", "principe", "solar"];
    for (const skin of skins) {
      if (skin.kind !== "sprite") continue;
      expect(Object.keys(skin.sprites).sort(), skin.id).toEqual([...AVATAR_MOODS].sort());
      // Lutadores têm, além das rotinas, os loops de combate (chi, chutes, socos, esferas do dragão).
      const expected = fighters.includes(skin.id) ? [...ACTIVITIES, ...FIGHT_ACTIVITIES] : [...ACTIVITIES];
      expect(Object.keys(skin.activities).sort(), skin.id).toEqual(expected.sort());
      expect(activitySprite(skin, "working"), skin.id).toMatch(/working.*\.webp/);
      expect(fightActivities(skin).length, skin.id).toBe(fighters.includes(skin.id) ? 4 : 0);
    }
  });

  it("inclui os avatares locais importados, com clipes mapeados existentes e sem repetir ids", () => {
    const locais = AVATAR_CATALOG.filter(
      (a): a is Model3DAvatarDefinition => a.kind === "model3d" && a.modelUrl.startsWith("/models/avatares-locais/")
    );
    expect(locais).toHaveLength(24);
    expect(new Set(AVATAR_CATALOG.map((a) => a.id)).size).toBe(AVATAR_CATALOG.length);
    expect(locais.find((m) => m.id === "ai-robot")?.motionStyle).toBe("roll");
    expect(locais.find((m) => m.id === "fiat-uno-1998")?.motionStyle).toBe("roll");
    expect(locais.find((m) => m.id === "minecraft-steve")?.motionStyle).toBe("patrol");
    expect(locais.find((m) => m.id === "doom-eternal-local")?.ignoreClips).toBe(true);
  });

  it("inclui os 5 personagens Doom como avatares 3D reais em tempo real (.glb)", () => {
    const models3d = AVATAR_CATALOG.filter(
      (a) => a.kind === "model3d" && a.modelUrl.startsWith("/models/doom/")
    );
    expect(models3d.map((m) => m.id).sort()).toEqual([
      "doom-classic",
      "doom-eternal",
      "doom-voxel-comando",
      "doom-voxel-crimson",
      "doom-voxel-verde",
    ]);
    for (const m of models3d) {
      if (m.kind !== "model3d") continue;
      expect(m.modelUrl).toMatch(/^\/models\/doom\/.+\/model\.glb$/);
      expect(m.thumbUrl).toMatch(/^\/models\/doom\/.+\/thumb\.png$/);
      expect(m.motionStyle).toBe("patrol");
      expect(fightActivities(m).length).toBe(4);
    }
  });

  it("volta para o primeiro avatar quando o id salvo não existe mais", () => {
    expect(findAvatar("skin-removida").id).toBe(AVATAR_CATALOG[0].id);
  });
});
