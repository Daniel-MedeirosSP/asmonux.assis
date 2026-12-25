"""Gera as 5 skins Doom (Doom Eternal Slayer, Doom Slayer Classic e 3 Voxel Marines)
para o acervo de avatares do Asmonux.Assis em loops WebP RGBA 384x384 transparentes.

Comportamento configurado:
- Descanso (idle / smile): animação andando (walk)
- Hora do almoço (lunch) e combate (fight / dragon_ball): atirando com a Super Shotgun + clarão (shoot)
- Trabalhando (working) e kick: correndo (run)
- Pensando / Falando / Alerta / Ouvindo: animações correspondentes do rig 3D

Uso (headless):
    blender -b --factory-startup --python scripts/blender/build_doom_skins.py -- \
        --glbs /caminho/para/doom_glbs --out src/avatars/skins [--size 384] [--fps 16]
"""

import argparse
import json
import math
import os
import shutil
import subprocess
import sys
import tempfile

import bpy
from mathutils import Vector

SKINS = [
    {
        "glb_dir": "doom-eternal-slayer",
        "id": "doom-eternal",
        "name": "Doom Eternal",
        "tagline": "Praetor Suit PBR: anda em descanso, dispara a Super Shotgun no almoço (3D, Blender)",
        "primaryColor": "#22c55e",
        "samples": 18,
        "frames": 24,
        "rimColor": (0.28, 1.0, 0.45),
        "camDist": 3.55,
    },
    {
        "glb_dir": "doom-slayer-classic",
        "id": "doom-classic",
        "name": "Doom Classic",
        "tagline": "Doom Slayer retrô com shotgun: patrulha andando e dispara no almoço (3D, Blender)",
        "primaryColor": "#4ade80",
        "samples": 16,
        "frames": 20,
        "rimColor": (0.38, 1.0, 0.52),
        "camDist": 3.45,
    },
    {
        "glb_dir": "doom-voxel-marine-green",
        "id": "doom-voxel-verde",
        "name": "Marine Verde",
        "tagline": "Doom Voxel Marine clássico: anda em descanso e dispara no almoço (3D, Blender)",
        "primaryColor": "#16a34a",
        "samples": 14,
        "frames": 18,
        "rimColor": (0.30, 1.0, 0.45),
        "camDist": 3.60,
    },
    {
        "glb_dir": "doom-voxel-marine-brown",
        "id": "doom-voxel-comando",
        "name": "Marine Comando",
        "tagline": "Doom Voxel Marine tático: patrulha andando e dispara no almoço (3D, Blender)",
        "primaryColor": "#f59e0b",
        "samples": 14,
        "frames": 18,
        "rimColor": (1.0, 0.68, 0.22),
        "camDist": 3.60,
    },
    {
        "glb_dir": "doom-voxel-marine-red",
        "id": "doom-voxel-crimson",
        "name": "Marine Crimson",
        "tagline": "Doom Voxel Marine escarlate: anda em descanso e dispara no almoço (3D, Blender)",
        "primaryColor": "#ef4444",
        "samples": 14,
        "frames": 18,
        "rimColor": (1.0, 0.30, 0.25),
        "camDist": 3.60,
    },
]

# Mapeamento dos 7 clipes renderizados para todos os humores e rotinas do Asmonux.Assis
CLIP_MAPPING = {
    # Humores (AVATAR_MOODS)
    "idle": "walk",          # Descanso: andando!
    "smile": "walk",         # Repouso pós-resposta: andando!
    "listening": "idle",
    "thinking": "thinking",
    "speaking": "talking",
    "angry": "alert",
    "cry": "thinking",
    "nauseous": "idle",
    "flu": "thinking",
    "migraine": "alert",
    # Rotinas do dia (ACTIVITIES)
    "lunch": "shoot",        # Hora do almoço: atirando com a shotgun!
    "working": "run",        # Processando: correndo!
    "coffee": "idle",
    "dinner": "talking",
    "water": "idle",
    # Treino de combate (FIGHT_ACTIVITIES)
    "fight": "shoot",
    "dragon_ball": "shoot",
    "kick": "run",
    "chi": "alert",
}

CLIP_ANGLES = {
    "walk": 26.0,      # 3/4 lateral-frontal destacando passada e armadura
    "run": 30.0,       # 3/4 agressivo na corrida
    "shoot": -26.0,    # 3/4 destacando Super Shotgun + clarão + visor
    "idle": 12.0,
    "thinking": 16.0,
    "talking": 10.0,
    "alert": -16.0,
}

UNIQUE_CLIPS = ["walk", "shoot", "run", "idle", "thinking", "talking", "alert"]


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    p = argparse.ArgumentParser()
    p.add_argument("--glbs", default="assets/models/doom", help="Pasta com subpastas doom-*/model.glb")
    p.add_argument("--out", default="src/avatars/skins", help="Pasta src/avatars/skins")
    p.add_argument("--size", type=int, default=384)
    p.add_argument("--fps", type=int, default=16)
    p.add_argument("--quality", type=int, default=84)
    p.add_argument("--only", default="", help="IDs de skin separados por vírgula")
    return p.parse_args(argv)


def encode_webp_pillow(frame_paths, out_path, fps, quality):
    duration_ms = max(30, int(round(1000.0 / fps)))
    py_code = f"""
import sys
from PIL import Image
paths = {json.dumps(frame_paths)}
imgs = [Image.open(p).convert("RGBA") for p in paths]
imgs[0].save(
    {json.dumps(out_path)},
    format="WEBP",
    save_all=True,
    append_images=imgs[1:],
    duration={duration_ms},
    loop=0,
    quality={int(quality)},
    method=4,
)
"""
    subprocess.run([sys.executable if shutil.which("python3") is None else "python3", "-c", py_code], check=True)


def get_mesh_bbox(objs):
    deps = bpy.context.evaluated_depsgraph_get()
    mins = Vector((1e9, 1e9, 1e9))
    maxs = Vector((-1e9, -1e9, -1e9))
    for o in objs:
        if o.type != "MESH" or not o.data.vertices:
            continue
        eo = o.evaluated_get(deps)
        mw = eo.matrix_world
        for c in eo.bound_box:
            wc = mw @ Vector(c)
            mins.x = min(mins.x, wc.x)
            mins.y = min(mins.y, wc.y)
            mins.z = min(mins.z, wc.z)
            maxs.x = max(maxs.x, wc.x)
            maxs.y = max(maxs.y, wc.y)
            maxs.z = max(maxs.z, wc.z)
    return mins, maxs


def setup_studio(scene, size, samples, rim_color):
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.cycles.samples = samples
    scene.cycles.use_denoising = True
    scene.cycles.max_bounces = 4
    scene.cycles.diffuse_bounces = 2
    scene.cycles.glossy_bounces = 2
    scene.render.resolution_x = size
    scene.render.resolution_y = size
    scene.render.resolution_percentage = 100
    scene.render.film_transparent = True
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGBA"
    scene.view_settings.view_transform = "AgX"

    world = bpy.data.worlds.new("DoomWorld")
    scene.world = world
    world.use_nodes = True
    bg = next(n for n in world.node_tree.nodes if n.type == "BACKGROUND")
    bg.inputs[0].default_value = (0.08, 0.10, 0.14, 1.0)
    bg.inputs[1].default_value = 0.55

    # Studio 3-point lighting + fiery muzzle accent light (toggled on shoot!)
    target = Vector((0.0, 0.0, 0.96))
    for name, loc, energy, lsize, color in (
        ("Key", (-2.6, -3.6, 3.2), 340, 2.2, (1.0, 0.96, 0.90)),
        ("Fill", (3.0, -2.6, 1.3), 130, 3.0, (0.76, 0.86, 1.0)),
        ("Rim", (2.0, 2.8, 2.4), 380, 1.8, rim_color),
        ("Rim2", (-2.2, 2.4, 2.0), 190, 1.8, (1.0, 0.52, 0.18)),
    ):
        ldata = bpy.data.lights.new(name, "AREA")
        ldata.energy = energy
        ldata.size = lsize
        ldata.color = color
        lob = bpy.data.objects.new(name, ldata)
        scene.collection.objects.link(lob)
        lob.location = loc
        lob.rotation_euler = (target - Vector(loc)).to_track_quat("-Z", "Y").to_euler()

    mf_data = bpy.data.lights.new("MuzzleLight", "POINT")
    mf_data.energy = 0.0
    mf_data.color = (1.0, 0.44, 0.08)
    mf_data.shadow_soft_size = 0.25
    mf_ob = bpy.data.objects.new("MuzzleLight", mf_data)
    scene.collection.objects.link(mf_ob)
    mf_ob.location = (-0.25, -1.25, 1.35)

    cam_data = bpy.data.cameras.new("Cam")
    cam_data.lens = 54
    cam_ob = bpy.data.objects.new("Cam", cam_data)
    scene.collection.objects.link(cam_ob)
    scene.camera = cam_ob
    return cam_ob, mf_ob


def aim_camera(cam_ob, target, az_deg, el_deg, dist):
    az = math.radians(az_deg)
    el = math.radians(el_deg)
    offset = Vector((math.sin(az) * math.cos(el), -math.cos(az) * math.cos(el), math.sin(el))) * dist
    cam_ob.location = target + offset
    cam_ob.rotation_euler = (target - cam_ob.location).to_track_quat("-Z", "Y").to_euler()


def build_one_skin(spec, args):
    glb_path = os.path.join(args.glbs, spec["glb_dir"], "model.glb")
    if not os.path.exists(glb_path):
        raise FileNotFoundError(f"GLB não encontrado: {glb_path}")

    out_dir = os.path.join(args.out, spec["id"])
    os.makedirs(out_dir, exist_ok=True)

    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    cam_ob, mf_ob = setup_studio(scene, args.size, spec["samples"], spec["rimColor"])

    bpy.ops.import_scene.gltf(filepath=glb_path)
    imp_objs = [o for o in bpy.data.objects if o.type in ("MESH", "ARMATURE", "EMPTY")]
    arm = next((o for o in imp_objs if o.type == "ARMATURE"), None)
    if not arm:
        raise RuntimeError(f"Armature não encontrada em {glb_path}")

    # Normalize all roots to 1.85m grounded at Z=0
    roots = [o for o in imp_objs if o.parent is None]
    wrap = bpy.data.objects.new("DoomRootWrap", None)
    scene.collection.objects.link(wrap)
    for r in roots:
        r.parent = wrap

    # Put armature in idle clip frame 1 to measure exact standing bbox
    act_map = {}
    for a in bpy.data.actions:
        key = a.name.lower().split(".")[0].strip()
        act_map[key] = a
    if arm.animation_data and arm.animation_data.nla_tracks:
        for tr in arm.animation_data.nla_tracks:
            k = tr.name.lower().strip()
            if tr.strips and tr.strips[0].action:
                act_map[k] = tr.strips[0].action

    if not arm.animation_data:
        arm.animation_data_create()
    for tr in list(arm.animation_data.nla_tracks):
        arm.animation_data.nla_tracks.remove(tr)

    ref_act = act_map.get("idle") or act_map.get("walk") or next(iter(act_map.values()))
    arm.animation_data.action = ref_act
    scene.frame_set(1)
    bpy.context.view_layer.update()

    mins, maxs = get_mesh_bbox(imp_objs)
    h = max((maxs - mins).z, 1e-4)
    sc = 1.85 / h
    wrap.scale = (sc, sc, sc)
    bpy.context.view_layer.update()
    mins, maxs = get_mesh_bbox(imp_objs)
    wrap.location = (-(mins.x + maxs.x) * 0.5, -(mins.y + maxs.y) * 0.5, -mins.z)
    bpy.context.view_layer.update()

    work = tempfile.mkdtemp(prefix=f"doom_skin_{spec['id']}_")
    rendered_clips = {}

    try:
        for clip_name in UNIQUE_CLIPS:
            act = act_map.get(clip_name) or ref_act
            arm.animation_data.action = act
            f_start, f_end = act.frame_range
            span = max(1.0, f_end - f_start)
            n_frames = spec["frames"]

            az = CLIP_ANGLES.get(clip_name, 14.0)
            # Pull camera slightly back on shoot so muzzle flash never clips out of frame!
            dist = spec["camDist"] + (0.42 if clip_name == "shoot" else 0.0)
            target_z = 0.97 if clip_name != "shoot" else 0.99
            aim_camera(cam_ob, Vector((0.0, 0.0, target_z)), az, 7.0, dist)

            clip_dir = os.path.join(work, clip_name)
            os.makedirs(clip_dir, exist_ok=True)
            frame_paths = []
            for idx in range(n_frames):
                t = idx / float(n_frames)
                fr = f_start + t * span
                scene.frame_set(int(round(fr)), subframe=fr - int(round(fr)) if fr >= int(round(fr)) else 0.0)
                if clip_name == "shoot" and 0.13 <= t <= 0.27:
                    blast = math.sin(((t - 0.13) / 0.14) * math.pi)
                    mf_ob.data.energy = 260.0 * blast
                else:
                    mf_ob.data.energy = 0.0
                fp = os.path.join(clip_dir, f"f_{idx:03d}.png")
                scene.render.filepath = fp
                bpy.ops.render.render(write_still=True)
                frame_paths.append(fp)

            clip_webp = os.path.join(work, f"{clip_name}.webp")
            # Slightly snappier fps for run/shoot
            clip_fps = args.fps + (4 if clip_name in ("run", "shoot") else 0)
            encode_webp_pillow(frame_paths, clip_webp, clip_fps, args.quality)
            rendered_clips[clip_name] = clip_webp
            print(f"[{spec['id']}] {clip_name} -> {os.path.getsize(clip_webp) // 1024} KB ({n_frames}f @ {clip_fps}fps)")

        # Copy mapped clips to all required mood/activity filenames
        for dest_name, src_clip in CLIP_MAPPING.items():
            shutil.copyfile(rendered_clips[src_clip], os.path.join(out_dir, f"{dest_name}.webp"))

        skin_manifest = {
            "id": spec["id"],
            "name": spec["name"],
            "tagline": spec["tagline"],
            "primaryColor": spec["primaryColor"],
            "fallbackMood": "idle",
            "motionStyle": "patrol",
            "lunchLabel": "atirando com a shotgun!",
        }
        with open(os.path.join(out_dir, "skin.json"), "w", encoding="utf-8") as f:
            json.dump(skin_manifest, f, indent=2, ensure_ascii=False)
            f.write("\n")

        print(f"DONE skin {spec['id']} -> {out_dir}")
    finally:
        shutil.rmtree(work, ignore_errors=True)


def main():
    args = parse_args()
    only = {s.strip() for s in args.only.split(",") if s.strip()}
    for spec in SKINS:
        if only and spec["id"] not in only:
            continue
        build_one_skin(spec, args)


if __name__ == "__main__":
    main()
