import {
  registerCustomAvatars,
  type AvatarDefinition,
  type Model3DAvatarDefinition,
  type SpriteAvatarDefinition,
} from "./catalog";

const DB_NAME = "asmonux-assis-custom-avatars-v1";
const STORE_NAME = "avatars";
const MAX_GLB_BYTES = 80 * 1024 * 1024; // 80 MB

interface StoredGlbAvatar {
  kind: "model3d";
  id: string;
  name: string;
  tagline: string;
  primaryColor: string;
  glbBytes: ArrayBuffer;
  thumbDataUrl?: string;
  motionStyle?: "patrol" | "float";
  lunchLabel?: string;
  createdAt: string;
}

interface StoredSpriteAvatar {
  kind: "sprite";
  id: string;
  name: string;
  tagline: string;
  primaryColor: string;
  idleDataUrl: string;
  lunchDataUrl?: string;
  motionStyle?: "patrol" | "float";
  lunchLabel?: string;
  createdAt: string;
}

type StoredCustomAvatar = StoredGlbAvatar | StoredSpriteAvatar;

// Fallback em memória para ambientes de teste (jsdom) sem IndexedDB
const memoryStore = new Map<string, StoredCustomAvatar>();
const activeObjectUrls = new Map<string, string>();

export function slugifyAvatarName(name: string): string {
  const base = name
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 36);
  return base || `avatar-${Date.now().toString(36)}`;
}

/** Valida o cabeçalho binário glTF 2.0 ("glTF", versão 2). */
export function isValidGlbBytes(buffer: ArrayBuffer | Uint8Array): boolean {
  const bytes = buffer instanceof Uint8Array ? buffer : new Uint8Array(buffer);
  if (bytes.byteLength < 12) return false;
  return bytes[0] === 0x67 && bytes[1] === 0x6c && bytes[2] === 0x54 && bytes[3] === 0x46;
}

function openDb(): Promise<IDBDatabase | null> {
  if (typeof indexedDB === "undefined") return Promise.resolve(null);
  return new Promise((resolve) => {
    try {
      const req = indexedDB.open(DB_NAME, 1);
      req.onupgradeneeded = () => {
        const db = req.result;
        if (!db.objectStoreNames.contains(STORE_NAME)) {
          db.createObjectStore(STORE_NAME, { keyPath: "id" });
        }
      };
      req.onsuccess = () => resolve(req.result);
      req.onerror = () => resolve(null);
    } catch {
      resolve(null);
    }
  });
}

async function readAllRecords(): Promise<StoredCustomAvatar[]> {
  const db = await openDb();
  if (!db) return Array.from(memoryStore.values());
  return new Promise((resolve) => {
    try {
      const tx = db.transaction(STORE_NAME, "readonly");
      const req = tx.objectStore(STORE_NAME).getAll();
      req.onsuccess = () => resolve((req.result as StoredCustomAvatar[]) || []);
      req.onerror = () => resolve([]);
    } catch {
      resolve([]);
    }
  });
}

async function putRecord(rec: StoredCustomAvatar): Promise<void> {
  const db = await openDb();
  if (!db) {
    memoryStore.set(rec.id, rec);
    return;
  }
  await new Promise<void>((resolve, reject) => {
    const tx = db.transaction(STORE_NAME, "readwrite");
    tx.objectStore(STORE_NAME).put(rec);
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error ?? new Error("Falha ao salvar avatar customizado."));
  });
}

async function deleteRecord(id: string): Promise<void> {
  const db = await openDb();
  if (!db) {
    memoryStore.delete(id);
    return;
  }
  await new Promise<void>((resolve, reject) => {
    const tx = db.transaction(STORE_NAME, "readwrite");
    tx.objectStore(STORE_NAME).delete(id);
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error ?? new Error("Falha ao remover avatar customizado."));
  });
}

function hydrateRecord(rec: StoredCustomAvatar): AvatarDefinition {
  if (rec.kind === "model3d") {
    let url = activeObjectUrls.get(rec.id);
    if (!url) {
      const blob = new Blob([rec.glbBytes], { type: "model/gltf-binary" });
      url =
        typeof URL !== "undefined" && typeof URL.createObjectURL === "function"
          ? URL.createObjectURL(blob)
          : `memory://${rec.id}.glb`;
      activeObjectUrls.set(rec.id, url);
    }
    const def: Model3DAvatarDefinition = {
      kind: "model3d",
      id: rec.id,
      name: rec.name,
      tagline: rec.tagline,
      primaryColor: rec.primaryColor,
      modelUrl: url,
      thumbUrl: rec.thumbDataUrl,
      motionStyle: rec.motionStyle ?? "patrol",
      lunchLabel: rec.lunchLabel ?? "atirando com a shotgun!",
      custom: true,
    };
    return def;
  }

  const def: SpriteAvatarDefinition = {
    kind: "sprite",
    id: rec.id,
    name: rec.name,
    tagline: rec.tagline,
    primaryColor: rec.primaryColor,
    motionStyle: rec.motionStyle ?? "patrol",
    lunchLabel: rec.lunchLabel,
    sprites: {
      idle: rec.idleDataUrl,
      smile: rec.idleDataUrl,
    },
    animated: ["idle", "smile"],
    activities: rec.lunchDataUrl ? { lunch: rec.lunchDataUrl } : {},
    blink: {},
    talk: {},
    fallbackMood: "idle",
    custom: true,
  };
  return def;
}

export async function loadCustomAvatars(): Promise<AvatarDefinition[]> {
  const records = await readAllRecords();
  records.sort((a, b) => a.name.localeCompare(b.name));
  const defs = records.map(hydrateRecord);
  registerCustomAvatars(defs);
  return defs;
}

export async function importCustomGlbAvatar(params: {
  name: string;
  tagline?: string;
  primaryColor?: string;
  glbBytes: ArrayBuffer;
  thumbDataUrl?: string;
}): Promise<{ avatar: AvatarDefinition; allCustom: AvatarDefinition[] }> {
  const name = params.name.trim();
  if (!name) throw new Error("Informe um nome para o novo avatar.");
  if (params.glbBytes.byteLength > MAX_GLB_BYTES) {
    throw new Error("Arquivo .glb excede o limite de 80 MB.");
  }
  if (!isValidGlbBytes(params.glbBytes)) {
    throw new Error("Arquivo inválido: selecione um modelo 3D .glb (glTF 2.0 binário).");
  }

  const id = `custom-${slugifyAvatarName(name)}`;
  const prevUrl = activeObjectUrls.get(id);
  if (prevUrl && typeof URL !== "undefined" && typeof URL.revokeObjectURL === "function") {
    URL.revokeObjectURL(prevUrl);
    activeObjectUrls.delete(id);
  }

  const record: StoredGlbAvatar = {
    kind: "model3d",
    id,
    name,
    tagline: params.tagline?.trim() || "Personagem 3D importado (.glb PBR)",
    primaryColor: params.primaryColor || "#22c55e",
    glbBytes: params.glbBytes,
    thumbDataUrl: params.thumbDataUrl,
    motionStyle: "patrol",
    lunchLabel: "atirando com a shotgun!",
    createdAt: new Date().toISOString(),
  };

  await putRecord(record);
  const allCustom = await loadCustomAvatars();
  const avatar = allCustom.find((a) => a.id === id) ?? hydrateRecord(record);
  return { avatar, allCustom };
}

export async function importCustomSpriteAvatar(params: {
  name: string;
  tagline?: string;
  primaryColor?: string;
  idleDataUrl: string;
  lunchDataUrl?: string;
}): Promise<{ avatar: AvatarDefinition; allCustom: AvatarDefinition[] }> {
  const name = params.name.trim();
  if (!name) throw new Error("Informe um nome para o novo avatar.");
  if (!params.idleDataUrl.startsWith("data:image/")) {
    throw new Error("Selecione uma imagem válida (.webp ou .png).");
  }

  const id = `custom-${slugifyAvatarName(name)}`;
  const record: StoredSpriteAvatar = {
    kind: "sprite",
    id,
    name,
    tagline: params.tagline?.trim() || "Skin personalizada importada",
    primaryColor: params.primaryColor || "#22c55e",
    idleDataUrl: params.idleDataUrl,
    lunchDataUrl: params.lunchDataUrl,
    motionStyle: "patrol",
    lunchLabel: params.lunchDataUrl ? "atirando com a shotgun!" : undefined,
    createdAt: new Date().toISOString(),
  };

  await putRecord(record);
  const allCustom = await loadCustomAvatars();
  const avatar = allCustom.find((a) => a.id === id) ?? hydrateRecord(record);
  return { avatar, allCustom };
}

export async function deleteCustomAvatar(id: string): Promise<AvatarDefinition[]> {
  const prevUrl = activeObjectUrls.get(id);
  if (prevUrl && typeof URL !== "undefined" && typeof URL.revokeObjectURL === "function") {
    URL.revokeObjectURL(prevUrl);
    activeObjectUrls.delete(id);
  }
  await deleteRecord(id);
  return loadCustomAvatars();
}

export function clearMemoryCustomAvatarsForTest(): void {
  for (const url of activeObjectUrls.values()) {
    if (typeof URL !== "undefined" && typeof URL.revokeObjectURL === "function") {
      try {
        URL.revokeObjectURL(url);
      } catch {
        // ignore
      }
    }
  }
  activeObjectUrls.clear();
  memoryStore.clear();
  registerCustomAvatars([]);
}
