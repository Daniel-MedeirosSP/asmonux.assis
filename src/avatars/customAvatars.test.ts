import { afterEach, describe, expect, it } from "vitest";
import { findAvatar, getAllAvatars } from "./catalog";
import {
  clearMemoryCustomAvatarsForTest,
  deleteCustomAvatar,
  importCustomGlbAvatar,
  importCustomSpriteAvatar,
  isValidGlbBytes,
} from "./customAvatars";

function makeMinimalGlb(): ArrayBuffer {
  const buf = new ArrayBuffer(12);
  const view = new DataView(buf);
  view.setUint8(0, 0x67); // g
  view.setUint8(1, 0x6c); // l
  view.setUint8(2, 0x54); // T
  view.setUint8(3, 0x46); // F
  view.setUint32(4, 2, true);
  view.setUint32(8, 12, true);
  return buf;
}

describe("entrada para novos avatares customizados (.glb 3D e WebP/PNG)", () => {
  afterEach(() => {
    clearMemoryCustomAvatarsForTest();
  });

  it("valida cabeçalho binário glTF 2.0 e rejeita arquivos inválidos", async () => {
    expect(isValidGlbBytes(makeMinimalGlb())).toBe(true);
    const invalid = new TextEncoder().encode("not-a-glb-model").buffer;
    expect(isValidGlbBytes(invalid)).toBe(false);
    await expect(
      importCustomGlbAvatar({ name: "Invalido", glbBytes: invalid })
    ).rejects.toThrow(/inválido/i);
  });

  it("importa um novo avatar .glb 3D, registra no catálogo e permite remoção", async () => {
    const { avatar } = await importCustomGlbAvatar({
      name: "Master Chief",
      tagline: "Spartan 117 custom",
      primaryColor: "#16a34a",
      glbBytes: makeMinimalGlb(),
    });
    expect(avatar.kind).toBe("model3d");
    expect(avatar.id).toBe("custom-master-chief");
    expect(avatar.custom).toBe(true);
    expect(findAvatar("custom-master-chief").name).toBe("Master Chief");
    expect(getAllAvatars().some((a) => a.id === "custom-master-chief")).toBe(true);

    await deleteCustomAvatar("custom-master-chief");
    expect(getAllAvatars().some((a) => a.id === "custom-master-chief")).toBe(false);
  });

  it("importa skin de imagem com loop opcional de almoço", async () => {
    const { avatar } = await importCustomSpriteAvatar({
      name: "Cyber Marine",
      idleDataUrl: "data:image/webp;base64,UklGRh4AAABXRUJQVlA4TBEAAAAvAAAAAAfQ//73v/+BiOh/AAA=",
      lunchDataUrl: "data:image/webp;base64,UklGRh4AAABXRUJQVlA4TBEAAAAvAAAAAAfQ//73v/+BiOh/AAA=",
    });
    expect(avatar.kind).toBe("sprite");
    if (avatar.kind === "sprite") {
      expect(avatar.activities.lunch).toBeTruthy();
      expect(avatar.motionStyle).toBe("patrol");
    }
  });
});
