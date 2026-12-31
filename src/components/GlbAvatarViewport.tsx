import React, { useEffect, useRef, useState } from "react";
import * as THREE from "three";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { RoomEnvironment } from "three/examples/jsm/environments/RoomEnvironment.js";
import type { AvatarClipRole, Model3DAvatarDefinition } from "../avatars/catalog";
import type { Activity, AvatarMood, PerformanceProfile } from "../types";

type ClipRole = AvatarClipRole;

const CLIP_PATTERNS: Record<ClipRole, RegExp[]> = {
  walk: [/walk/i, /andar/i, /march/i, /stride/i],
  run: [/run/i, /sprint/i, /correr/i, /jog/i, /dash/i],
  shoot: [/shoot/i, /shotgun/i, /fire/i, /atir/i, /blast/i, /gun/i],
  idle: [/idle/i, /stand/i, /breath/i, /parado/i],
  thinking: [/think/i, /pens/i, /ponder/i],
  talking: [/talk/i, /speak/i, /fal/i, /chat/i],
  alert: [/alert/i, /attack/i, /combat/i, /ready/i, /fight/i],
};

function resolveDesiredRole(
  mood: AvatarMood,
  activity?: Activity | null,
  stayUpright?: boolean
): ClipRole {
  if (activity === "lunch" || activity === "fight" || activity === "dragon_ball") return "shoot";
  if (activity === "working" || activity === "kick") return "run";
  if (activity === "chi") return "alert";
  if (activity === "coffee" || activity === "water") return "idle";
  if (activity === "dinner") return "talking";
  if (mood === "thinking") return "thinking";
  if (mood === "speaking") return "talking";
  if (mood === "angry" || mood === "migraine") return "alert";
  if (mood === "listening") return "idle";
  if (mood === "cry" || mood === "flu" || mood === "nauseous") return "thinking";
  // Modelos configurados como "float" ou "roll" ficam em pé/rodando suavemente em vez de marchar.
  return stayUpright ? "idle" : "walk";
}

function lerpAngle(a: number, b: number, alpha: number): number {
  let diff = ((b - a + Math.PI) % (Math.PI * 2)) - Math.PI;
  if (diff < -Math.PI) diff += Math.PI * 2;
  return a + diff * alpha;
}

/**
 * Calcula a bounding box REAL no mundo (incluindo deformação de SkinnedMesh na pose ativa).
 * Evita o bug clássico de Box3().setFromObject() usar a bind pose deitada/descalibrada em glTFs rigados.
 */
function computeSkinnedBounds(root: THREE.Object3D): THREE.Box3 {
  root.updateMatrixWorld(true);
  const box = new THREE.Box3();
  const v = new THREE.Vector3();

  root.traverse((node) => {
    const mesh = node as THREE.Mesh;
    if (!mesh.isMesh || !mesh.geometry) return;
    const pos = mesh.geometry.getAttribute("position");
    if (!pos || pos.count === 0) return;

    const skinned = node as THREE.SkinnedMesh;
    const isSkinned = Boolean(skinned.isSkinnedMesh && skinned.skeleton && typeof skinned.applyBoneTransform === "function");
    if (isSkinned) {
      skinned.skeleton.update();
    }

    // Amostragem uniforme rápida (<= 1500 vértices por malha, < 1ms no total)
    const step = Math.max(1, Math.floor(pos.count / 1500));
    for (let i = 0; i < pos.count; i += step) {
      v.fromBufferAttribute(pos, i);
      if (isSkinned) {
        skinned.applyBoneTransform(i, v);
      }
      v.applyMatrix4(mesh.matrixWorld);
      if (Number.isFinite(v.x) && Number.isFinite(v.y) && Number.isFinite(v.z)) {
        box.expandByPoint(v);
      }
    }
  });

  return box;
}

function disposeSceneObject(root: THREE.Object3D | null) {
  if (!root) return;
  root.traverse((obj) => {
    const mesh = obj as THREE.Mesh;
    if (mesh.geometry) mesh.geometry.dispose();
    if (mesh.material) {
      const mats = Array.isArray(mesh.material) ? mesh.material : [mesh.material];
      for (const m of mats) {
        for (const v of Object.values(m)) {
          if (v && typeof v === "object" && "isTexture" in v && (v as THREE.Texture).isTexture) {
            (v as THREE.Texture).dispose();
          }
        }
        m.dispose();
      }
    }
  });
}

interface GlbAvatarViewportProps {
  avatar: Model3DAvatarDefinition;
  mood: AvatarMood;
  activity?: Activity | null;
  size: number;
  /** Permite arrastar para girar em 360° (usado no preview da aba Avatares, nunca no widget flutuante). */
  interactive?: boolean;
  /** Perfil de renderização 3D: performance (Celeron/4 GB), balanced (padrão) ou quality (60 FPS + Retina). */
  qualityPreset?: PerformanceProfile;
}

/**
 * Renderizador WebGL PBR 3D em tempo real (Three.js + RoomEnvironment + ACESFilmic)
 * com fundo transparente, giro/locomoção 3D real e ajuste automático Performance vs Qualidade.
 */
export const GlbAvatarViewport: React.FC<GlbAvatarViewportProps> = ({
  avatar,
  mood,
  activity,
  size,
  interactive = false,
  qualityPreset = "balanced",
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const rendererRef = useRef<THREE.WebGLRenderer | null>(null);
  const stayUpright = avatar.motionStyle === "float";
  const isRolled = avatar.motionStyle === "roll";
  const roleRef = useRef<ClipRole>(resolveDesiredRole(mood, activity, stayUpright));
  const moodRef = useRef<AvatarMood>(mood);
  const activityRef = useRef<Activity | null | undefined>(activity);
  const userOrbitRef = useRef(0);
  const dragRef = useRef<{ active: boolean; startX: number; startOrbit: number }>({
    active: false,
    startX: 0,
    startOrbit: 0,
  });
  const [fallback, setFallback] = useState(false);

  roleRef.current = resolveDesiredRole(mood, activity, stayUpright);
  moodRef.current = mood;
  activityRef.current = activity;

  // Redimensionamento leve sem destruir contexto WebGL nem recarregar o .glb!
  useEffect(() => {
    const r = rendererRef.current;
    if (r) {
      r.setSize(size, size, false);
    }
  }, [size]);

  useEffect(() => {
    setFallback(false);
    userOrbitRef.current = 0;
    const canvas = canvasRef.current;
    if (!canvas) return;

    const isPerf = qualityPreset === "performance";
    const isQuality = qualityPreset === "quality";
    const maxDpr = isPerf ? 1.0 : isQuality ? 2.0 : 1.35;
    const focusedMinMs = isPerf ? 55 : isQuality ? 16 : 33; // ~18 FPS / 60 FPS / 30 FPS
    const bgDelayMs = isPerf ? 200 : isQuality ? 66 : 95; // ~5 FPS / 15 FPS / 10 FPS

    let renderer: THREE.WebGLRenderer;
    try {
      renderer = new THREE.WebGLRenderer({
        canvas,
        antialias: !isPerf,
        alpha: true,
        powerPreference: isQuality ? "high-performance" : "low-power",
      });
    } catch {
      setFallback(true);
      return;
    }
    rendererRef.current = renderer;

    let disposed = false;
    let rafId = 0;
    let bgTimeoutId = 0;

    renderer.outputColorSpace = THREE.SRGBColorSpace;
    renderer.toneMapping = THREE.ACESFilmicToneMapping;
    renderer.toneMappingExposure = isPerf ? 1.24 : 1.18;
    renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, maxDpr));
    renderer.setSize(size, size, false);

    const baseCamY = avatar.cameraY ?? 0.98;
    const baseCamZ = avatar.cameraZ ?? 3.55;
    const baseLookY = avatar.lookAtY ?? 0.92;

    const scene = new THREE.Scene();
    const camera = new THREE.PerspectiveCamera(34, 1, 0.1, 30);
    camera.position.set(0, baseCamY, baseCamZ);
    camera.lookAt(0, baseLookY, 0);

    // No modo Performance (Celeron / 4 GB), pula PMREMGenerator pesado para economizar ~25 MB de VRAM/RAM.
    let pmrem: THREE.PMREMGenerator | null = null;
    let envRT: THREE.WebGLRenderTarget | null = null;
    if (!isPerf) {
      pmrem = new THREE.PMREMGenerator(renderer);
      const envScene = new RoomEnvironment();
      envRT = pmrem.fromScene(envScene, 0.04);
      scene.environment = envRT.texture;
      if ("environmentIntensity" in scene) {
        (scene as THREE.Scene & { environmentIntensity: number }).environmentIntensity = isQuality ? 0.85 : 0.72;
      }
      envScene.dispose();
    }

    // Iluminação 3D PBR de estúdio (3 pontos + contraluz na cor do personagem + clarão dinâmico)
    scene.add(new THREE.HemisphereLight(0xdbeafe, 0x1e293b, 0.78));

    const keyLight = new THREE.DirectionalLight(0xfff7ed, 2.35);
    keyLight.position.set(2.2, 3.6, 3.2);
    scene.add(keyLight);

    const fillLight = new THREE.DirectionalLight(0x93c5fd, 0.92);
    fillLight.position.set(-2.6, 1.9, 2.4);
    scene.add(fillLight);

    const rimColor = new THREE.Color(avatar.primaryColor || "#22c55e");
    const rimLight = new THREE.DirectionalLight(rimColor, 2.0);
    rimLight.position.set(-1.6, 2.4, -2.5);
    scene.add(rimLight);

    const rimWarm = new THREE.DirectionalLight(0xf97316, 1.05);
    rimWarm.position.set(2.1, 2.0, -2.1);
    scene.add(rimWarm);

    const stageGroup = new THREE.Group();
    scene.add(stageGroup);

    const muzzleLight = new THREE.PointLight(0xff6b1a, 0, 6.2, 1.45);
    muzzleLight.position.set(0.1, 1.32, 1.15);
    stageGroup.add(muzzleLight);

    const pivot = new THREE.Group();
    stageGroup.add(pivot);

    let model: THREE.Object3D | null = null;
    let baseScale = new THREE.Vector3(1, 1, 1);
    let mixer: THREE.AnimationMixer | null = null;
    const actions = new Map<ClipRole, THREE.AnimationAction>();
    let activeAction: THREE.AnimationAction | null = null;
    let appliedRole: ClipRole | null = null;
    let baseX = 0;
    let baseY = 0;

    // Partes móveis procedurais detectadas por nome (asas, rabos/caudas e rodas)
    const wingNodes: Array<{ obj: THREE.Object3D; baseRotZ: number; side: number }> = [];
    const tailNodes: Array<{ obj: THREE.Object3D; baseRotY: number; baseRotZ: number }> = [];
    const wheelNodes: Array<{ obj: THREE.Object3D }> = [];

    // Locomoção 3D real: marcha longa em uma direção (~12s) antes de virar suavemente em 3D para o outro lado!
    let posX = 0;
    let posZ = 0;
    let locoDir = 1;
    let locoYaw = 1.12;
    let legElapsed = 6.0;
    let currentOrbit = 0;
    let camZCur = baseCamZ;
    let camRecoil = 0;

    const switchRole = (role: ClipRole) => {
      appliedRole = role;
      const next = actions.get(role) ?? actions.get("walk") ?? actions.get("idle") ?? null;
      if (!next) return;
      if (activeAction && activeAction !== next) {
        next.reset();
        next.enabled = true;
        next.setEffectiveTimeScale(1);
        next.setEffectiveWeight(1);
        next.play();
        activeAction.crossFadeTo(next, 0.28, true);
      } else if (!activeAction) {
        next.reset();
        next.play();
      }
      activeAction = next;
    };

    const loader = new GLTFLoader();
    loader.load(
      avatar.modelUrl,
      (gltf) => {
        if (disposed) {
          disposeSceneObject(gltf.scene);
          return;
        }
        const root = gltf.scene;
        root.traverse((node) => {
          const nodeName = (node.name || "").toLowerCase();
          if (/wheel|roda|tire|tyre|pneu|roller|tread/.test(nodeName)) {
            wheelNodes.push({ obj: node });
          } else if (/wing|asa|pinion/.test(nodeName)) {
            const side = /(^|[_\-. ])(l|left|esq)([_\-. ]|$)/.test(nodeName)
              ? 1
              : /(^|[_\-. ])(r|right|dir)([_\-. ]|$)/.test(nodeName)
                ? -1
                : node.position.x < 0
                  ? 1
                  : -1;
            wingNodes.push({ obj: node, baseRotZ: node.rotation.z, side });
          } else if (/tail|rabo|cauda/.test(nodeName)) {
            tailNodes.push({ obj: node, baseRotY: node.rotation.y, baseRotZ: node.rotation.z });
          }
          const m = node as THREE.Mesh;
          if (m.isMesh) {
            m.frustumCulled = false;
            if (m.material) {
              const mats = Array.isArray(m.material) ? m.material : [m.material];
              for (const mat of mats) {
                const std = mat as THREE.MeshStandardMaterial;
                if ("envMapIntensity" in std) {
                  std.envMapIntensity = 0.9;
                }
                // Preserva paletas 1D de modelos voxel (ex.: 256x1) sem borramento bilinear!
                const mapImg = std.map?.image as { height?: number } | undefined;
                if (std.map && mapImg && typeof mapImg.height === "number" && mapImg.height <= 4) {
                  std.map.magFilter = THREE.NearestFilter;
                  std.map.minFilter = THREE.NearestFilter;
                  std.map.generateMipmaps = false;
                  std.map.needsUpdate = true;
                }
              }
            }
          }
        });

        pivot.add(root);
        model = root;

        // 1. Configura o AnimationMixer e aplica o frame 0 de repouso ANTES de medir a altura!
        //    Assim, esqueletos com _rootJoint rotacionado (ex.: Doom Eternal) já ficam em pé na medição.
        const clips = avatar.ignoreClips ? [] : gltf.animations || [];
        if (clips.length > 0) {
          mixer = new THREE.AnimationMixer(root);
          (Object.keys(CLIP_PATTERNS) as ClipRole[]).forEach((role) => {
            const named = avatar.clipRoles?.[role];
            const clip =
              (named ? clips.find((c) => c.name === named) : undefined) ??
              clips.find((c) => CLIP_PATTERNS[role].some((re) => re.test(c.name)));
            if (clip) {
              const act = mixer!.clipAction(clip);
              act.setLoop(THREE.LoopRepeat, Infinity);
              actions.set(role, act);
            }
          });
          if (!actions.has("idle") && clips[0]) {
            actions.set("idle", mixer.clipAction(clips[0]));
          }
          const refAct = actions.get("idle") ?? actions.get("walk") ?? Array.from(actions.values())[0];
          if (refAct) {
            refAct.reset();
            refAct.play();
            mixer.update(0);
          }
        }

        // 2. Mede a bounding box REAL pós-skinning e normaliza para 1.80m com botas exatamente em Y=0!
        const box = computeSkinnedBounds(root);
        const dim = new THREE.Vector3();
        box.getSize(dim);
        const sc = (dim.y > 0.01 ? 1.80 / dim.y : 1) * (avatar.scale ?? 1);
        root.scale.multiplyScalar(sc);
        baseScale.copy(root.scale);

        const box2 = computeSkinnedBounds(root);
        const center2 = new THREE.Vector3();
        box2.getCenter(center2);
        root.position.x -= center2.x;
        root.position.z -= center2.z;
        root.position.y -= box2.min.y;
        baseX = root.position.x;
        baseY = root.position.y;

        if (mixer) {
          mixer.stopAllAction();
          activeAction = null;
          switchRole(roleRef.current);
        }
      },
      undefined,
      () => {
        if (!disposed) setFallback(true);
      }
    );

    const boundX = 0.42;
    let lastRenderMs = 0;
    let focused = typeof document === "undefined" ? true : document.hasFocus();

    const scheduleNext = () => {
      if (disposed || document.hidden) return;
      if (focused) {
        rafId = window.requestAnimationFrame(tick);
      } else {
        // Em segundo plano: intervalo adaptativo (~5 FPS em Performance, ~10 FPS Equilibrado, ~15 FPS Qualidade).
        bgTimeoutId = window.setTimeout(() => {
          if (!disposed && !document.hidden) {
            rafId = window.requestAnimationFrame(tick);
          }
        }, bgDelayMs);
      }
    };

    const wakeLoop = () => {
      if (disposed || document.hidden) return;
      window.clearTimeout(bgTimeoutId);
      window.cancelAnimationFrame(rafId);
      lastRenderMs = 0;
      rafId = window.requestAnimationFrame(tick);
    };

    const onFocus = () => {
      focused = true;
      wakeLoop();
    };
    const onBlur = () => {
      focused = false;
    };
    const onVisibility = () => {
      if (document.hidden) {
        window.clearTimeout(bgTimeoutId);
        window.cancelAnimationFrame(rafId);
      } else {
        wakeLoop();
      }
    };
    window.addEventListener("focus", onFocus);
    window.addEventListener("blur", onBlur);
    document.addEventListener("visibilitychange", onVisibility);

    const tick = (now: number) => {
      if (disposed || document.hidden) return;

      // Em foco: limita FPS conforme o perfil selecionado (18 / 30 / 60 FPS).
      if (focused && lastRenderMs > 0 && now - lastRenderMs < focusedMinMs) {
        rafId = window.requestAnimationFrame(tick);
        return;
      }
      const dt = lastRenderMs > 0 ? Math.min(0.1, (now - lastRenderMs) * 0.001) : 0.033;
      lastRenderMs = now;
      const t = now * 0.001;
      const role = roleRef.current;

      if (role !== appliedRole && mixer) {
        switchRole(role);
      }

      if (mixer) {
        mixer.update(dt);
      } else if (model) {
        // Animações procedurais expressivas (estilo Zéfiro/Bento) para modelos 3D sem clipes embutidos.
        const curMood = moodRef.current;
        const curAct = activityRef.current;
        let offY = 0;
        let offX = 0;
        let tiltX = 0;
        let tiltZ = 0;
        let swayY = 0;
        let sqY = 1;
        let sqXZ = 1;

        if (isRolled) {
          // Veículos/robôs com rodas: vibração sutil de motor + inclinação, sempre colados no chão.
          if (curMood === "speaking" || curMood === "smile") {
            const b = Math.sin(t * 7.5);
            sqY = 1 + b * 0.025;
            sqXZ = 1 - b * 0.015;
            tiltX = Math.sin(t * 3.8) * 0.03;
          } else if (curMood === "angry") {
            offX = Math.sin(t * 38.0) * 0.018;
            tiltX = 0.04;
          } else {
            sqY = 1 + Math.sin(t * 14.0) * 0.008;
          }
        } else if (curAct === "coffee" || curAct === "water") {
          const sip = Math.pow(Math.max(0, Math.sin(t * 2.2)), 2);
          tiltX = -sip * 0.14;
          offY = Math.sin(t * 2.2) * 0.02;
          sqY = 1 + sip * 0.02;
        } else if (curAct === "lunch") {
          const chomp = Math.abs(Math.sin(t * 5.2));
          offY = chomp * 0.055;
          tiltX = Math.sin(t * 5.2) * 0.08;
          sqY = 1 + Math.sin(t * 10.4) * 0.035;
          sqXZ = 1 - Math.sin(t * 10.4) * 0.02;
        } else if (curAct === "dinner") {
          const talk = Math.abs(Math.sin(t * 6.5));
          offY = talk * 0.04;
          tiltX = Math.sin(t * 6.5) * 0.07;
          tiltZ = Math.sin(t * 3.2) * 0.05;
          sqY = 1 + talk * 0.03;
          sqXZ = 1 - talk * 0.015;
        } else if (curAct === "working" || curMood === "thinking") {
          swayY = Math.sin(t * 1.4) * 0.20;
          tiltZ = Math.sin(t * 1.8) * 0.09;
          tiltX = 0.06 + Math.sin(t * 3.2) * 0.03;
          offY = Math.sin(t * 2.6) * 0.03;
          sqY = 1 + Math.sin(t * 2.6) * 0.018;
        } else if (curMood === "speaking") {
          const talk = Math.sin(t * 9.0);
          offY = Math.abs(talk) * 0.05;
          tiltX = Math.sin(t * 5.5) * 0.07;
          tiltZ = Math.sin(t * 3.6) * 0.06;
          sqY = 1 + talk * 0.042;
          sqXZ = 1 - talk * 0.024;
        } else if (curMood === "smile") {
          const hop = Math.abs(Math.sin(t * 5.0));
          offY = hop * 0.14;
          tiltZ = Math.sin(t * 5.0) * 0.10;
          sqY = 1 + (hop - 0.5) * 0.07;
          sqXZ = 1 - (hop - 0.5) * 0.04;
        } else if (curMood === "listening") {
          tiltX = 0.10;
          tiltZ = 0.08 + Math.sin(t * 1.8) * 0.03;
          offY = Math.sin(t * 2.4) * 0.025;
          sqY = 1 + Math.sin(t * 2.4) * 0.02;
        } else if (curMood === "angry") {
          offX = Math.sin(t * 42.0) * 0.028;
          tiltX = 0.13;
          tiltZ = Math.sin(t * 18.0) * 0.05;
          sqY = 1 + Math.sin(t * 24.0) * 0.025;
          sqXZ = 1 - Math.sin(t * 24.0) * 0.015;
        } else if (curMood === "cry") {
          offX = Math.sin(t * 26.0) * 0.012;
          tiltX = 0.16 + Math.sin(t * 6.0) * 0.03;
          sqY = 0.93 + Math.sin(t * 6.0) * 0.022;
          sqXZ = 1.04 - Math.sin(t * 6.0) * 0.012;
        } else if (curMood === "nauseous") {
          tiltZ = Math.sin(t * 1.9) * 0.15;
          tiltX = Math.cos(t * 1.4) * 0.09;
          offY = Math.sin(t * 1.9) * 0.035;
        } else if (curMood === "flu") {
          offX = Math.sin(t * 36.0) * 0.016;
          tiltX = 0.10;
          sqY = 0.95 + Math.sin(t * 3.0) * 0.015;
        } else if (curMood === "migraine") {
          const pulse = Math.pow(Math.max(0, Math.sin(t * 4.5)), 3);
          tiltZ = 0.11 + pulse * 0.08;
          tiltX = 0.06 + pulse * 0.05;
          offX = pulse * Math.sin(t * 35.0) * 0.015;
        } else {
          // Idle: respiração suave, balanço leve e olhar sereno (estilo Zéfiro/Bento).
          const breath = Math.sin(t * 2.1);
          sqY = 1 + breath * 0.024;
          sqXZ = 1 - breath * 0.014;
          offY = Math.max(0, breath) * 0.03;
          tiltZ = Math.sin(t * 1.1) * 0.038;
          swayY = Math.sin(t * 0.75) * 0.09;
        }

        model.position.y = baseY + offY;
        model.position.x += (baseX + offX - model.position.x) * Math.min(1, dt * 18.0);
        model.scale.set(baseScale.x * sqXZ, baseScale.y * sqY, baseScale.z * sqXZ);
        pivot.rotation.z = tiltZ;
        if (!isRolled) {
          pivot.rotation.x = tiltX;
        }
        locoYaw += swayY * dt * 0.5;
      }

      // Animações secundárias procedurais (asas batendo, rabo balançando, rodas girando)
      for (const w of wingNodes) {
        w.obj.rotation.z = w.baseRotZ + Math.sin(t * 3.8) * 0.22 * w.side;
      }
      for (const tl of tailNodes) {
        tl.obj.rotation.y = tl.baseRotY + Math.sin(t * 3.2) * 0.26;
        tl.obj.rotation.z = tl.baseRotZ + Math.cos(t * 1.6) * 0.08;
      }

      // Locomoção 3D: "roll" desliza suavemente como um carro sobre rodas (zero pulo);
      // "walk"/"run" marcham sem salto; "float" permanece em pé de frente.
      const prevX = posX;
      if (isRolled && (role === "walk" || role === "run")) {
        const legDuration = role === "run" ? 4.5 : 8.0;
        const desiredYaw = locoDir > 0 ? 1.05 : -1.05;
        let err = ((desiredYaw - locoYaw + Math.PI) % (Math.PI * 2)) - Math.PI;
        if (err < -Math.PI) err += Math.PI * 2;
        const turnBrake = Math.max(0.08, Math.cos(Math.min(Math.abs(err), Math.PI * 0.48)));
        if (Math.abs(err) < 0.35) {
          legElapsed += dt;
        }
        const progress = Math.min(1, legElapsed / legDuration);
        const targetX = locoDir > 0 ? -boundX + 2 * boundX * progress : boundX - 2 * boundX * progress;
        posX += (targetX - posX) * Math.min(1, dt * 4.2 * turnBrake);
        if (legElapsed >= legDuration) {
          legElapsed = 0;
          locoDir = -locoDir;
        }
        posZ += (0 - posZ) * Math.min(1, dt * 4.0);
        locoYaw = lerpAngle(locoYaw, desiredYaw, Math.min(1, dt * 3.8));
      } else if (role === "walk" || role === "run") {
        const legDuration = role === "run" ? 6.0 : 12.0;
        const desiredYaw = locoDir > 0 ? 1.12 : -1.12;
        let err = ((desiredYaw - locoYaw + Math.PI) % (Math.PI * 2)) - Math.PI;
        if (err < -Math.PI) err += Math.PI * 2;
        const turnBrake = Math.max(0.10, Math.cos(Math.min(Math.abs(err), Math.PI * 0.48)));

        // Só avança o tempo da perna quando já virou para a nova direção
        if (Math.abs(err) < 0.35) {
          legElapsed += dt;
        }
        const progress = Math.min(1, legElapsed / legDuration);
        const targetX = locoDir > 0 ? -boundX + 2 * boundX * progress : boundX - 2 * boundX * progress;
        posX += (targetX - posX) * Math.min(1, dt * 3.5 * turnBrake);

        if (legElapsed >= legDuration) {
          legElapsed = 0;
          locoDir = -locoDir;
        }

        const targetZ = Math.sin((posX / boundX) * Math.PI * 0.65) * 0.06;
        posZ += (targetZ - posZ) * Math.min(1, dt * 3.0);
        locoYaw = lerpAngle(locoYaw, desiredYaw, Math.min(1, dt * (role === "run" ? 4.2 : 2.8)));
      } else {
        // Centraliza suavemente e gira em 3D para encarar o usuário ou ângulo de disparo
        legElapsed = 0;
        posX += (0 - posX) * Math.min(1, dt * 4.2);
        const targetZ = role === "shoot" ? 0.04 : 0;
        posZ += (targetZ - posZ) * Math.min(1, dt * 4.2);
        const desiredYaw = role === "shoot" ? -0.44 : role === "alert" ? 0.30 : 0.16;
        locoYaw = lerpAngle(locoYaw, desiredYaw, Math.min(1, dt * 5.2));
      }

      // Velocidade horizontal real para girar rodas e dar inclinação suave ao acelerar/frear
      const speedX = dt > 0 ? (posX - prevX) / dt : 0;
      for (const wh of wheelNodes) {
        wh.obj.rotation.x += Math.abs(speedX) * dt * 8.0;
      }
      if (isRolled && model) {
        const targetTilt = Math.max(-0.07, Math.min(0.07, Math.abs(speedX) * 0.25));
        pivot.rotation.x += (targetTilt - pivot.rotation.x) * Math.min(1, dt * 6.0);
      } else if (mixer) {
        pivot.rotation.x = 0;
      }

      pivot.position.set(posX, 0, posZ);
      pivot.rotation.y = locoYaw;

      currentOrbit += (userOrbitRef.current - currentOrbit) * Math.min(1, dt * 7.0);
      stageGroup.rotation.y = currentOrbit;

      // Afasta levemente a câmera no disparo para enquadrar 100% da Super Shotgun + clarão 3D
      const targetCamZ = role === "shoot" ? baseCamZ + 0.48 : baseCamZ;
      camZCur += (targetCamZ - camZCur) * Math.min(1, dt * 5.0);

      if (role === "shoot") {
        const dur = activeAction?.getClip()?.duration || 1.25;
        const phase = activeAction ? (activeAction.time % dur) / dur : (t % 1.25) / 1.25;
        const flash = phase >= 0.12 && phase <= 0.27 ? Math.sin(((phase - 0.12) / 0.15) * Math.PI) : 0;
        const fwdX = Math.sin(locoYaw);
        const fwdZ = Math.cos(locoYaw);
        muzzleLight.position.set(posX + fwdX * 1.1, 1.32, posZ + fwdZ * 1.1);
        muzzleLight.intensity = flash * 22;
        camRecoil = Math.max(camRecoil * Math.exp(-dt * 12), flash * 0.075);
      } else {
        muzzleLight.intensity = 0;
        camRecoil *= Math.exp(-dt * 12);
      }

      camera.position.set(posX * 0.15, baseCamY + camRecoil * 0.4, camZCur + camRecoil);
      camera.lookAt(posX * 0.2, baseLookY, 0);

      renderer.render(scene, camera);
      scheduleNext();
    };

    scheduleNext();

    return () => {
      disposed = true;
      window.removeEventListener("focus", onFocus);
      window.removeEventListener("blur", onBlur);
      document.removeEventListener("visibilitychange", onVisibility);
      window.clearTimeout(bgTimeoutId);
      window.cancelAnimationFrame(rafId);
      if (mixer) mixer.stopAllAction();
      disposeSceneObject(model);
      if (envRT) envRT.dispose();
      if (pmrem) pmrem.dispose();
      rendererRef.current = null;
      renderer.dispose();
    };
  }, [avatar.modelUrl, avatar.primaryColor, avatar.cameraY, avatar.cameraZ, avatar.lookAtY, qualityPreset]);

  if (fallback) {
    if (avatar.thumbUrl) {
      return (
        <img
          src={avatar.thumbUrl}
          width={size}
          height={size}
          alt={avatar.name}
          draggable={false}
          className="avatar-svg avatar-sprite"
        />
      );
    }
    return (
      <span
        className="avatar-3d-fallback"
        style={{ width: size, height: size, borderColor: avatar.primaryColor }}
        data-testid="avatar-3d-fallback"
      >
        3D
      </span>
    );
  }

  return (
    <canvas
      ref={canvasRef}
      width={size}
      height={size}
      className={`avatar-svg avatar-glb-canvas${interactive ? " interactive" : ""}`}
      data-testid="avatar-glb-canvas"
      title={interactive ? "Arraste para girar o modelo 3D · Duplo clique centraliza" : undefined}
      style={{ width: size, height: size }}
      onPointerDown={
        interactive
          ? (e) => {
              e.stopPropagation();
              dragRef.current = {
                active: true,
                startX: e.clientX,
                startOrbit: userOrbitRef.current,
              };
              e.currentTarget.setPointerCapture?.(e.pointerId);
            }
          : undefined
      }
      onPointerMove={
        interactive
          ? (e) => {
              if (!dragRef.current.active) return;
              userOrbitRef.current = dragRef.current.startOrbit + (e.clientX - dragRef.current.startX) * 0.015;
            }
          : undefined
      }
      onPointerUp={
        interactive
          ? (e) => {
              dragRef.current.active = false;
              e.currentTarget.releasePointerCapture?.(e.pointerId);
            }
          : undefined
      }
      onDoubleClick={
        interactive
          ? (e) => {
              e.stopPropagation();
              userOrbitRef.current = 0;
            }
          : undefined
      }
    />
  );
};
