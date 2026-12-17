"""Gera a skin "Androide" em 3D, modelada a partir da referência da Androide 18 (2dAvator/Androide18_Trans.webp).

Regata preta, mangas compridas listradas em cinza e branco, saia azul com cinto laranja e fivela dourada,
legging escura, botas marrons altas e cabelo loiro liso na altura do queixo. Usa as peças de desenho de
toon_common.py (não o boneco do Zéfiro).

Uso (headless):
    blender -b --factory-startup --python scripts/blender/build_androide_skin.py -- \
        --out src/avatars/skins/androide --blend assets/blender/androide.blend
"""

import math
import os
import sys

try:
    HERE = os.path.dirname(os.path.abspath(__file__))
except NameError:  # pragma: no cover - blender sem __file__
    HERE = os.path.abspath("scripts/blender")
sys.path.insert(0, HERE)

import bpy  # noqa: E402,F401
from mathutils import Vector  # noqa: E402

import build_zefiro_skin as Z  # noqa: E402
import fighter_common as F  # noqa: E402
import skin_common as C  # noqa: E402
import toon_common as T  # noqa: E402

SKIN = "#fbddc6"

# Rosto fino e queixo pontudo; olhos azuis rasgados e sobrancelhas finas.
T.set_head((0.0, 0.0, 0.42), (0.34, 0.32, 0.42), jaw=0.5)
Z.EYE_X, Z.EYE_Z, Z.EYE_R = 0.125, 0.46, (0.072, 0.062, 0.078)
Z.MOUTH_Z = 0.16
C.tilt_lids(8, open_more=12)
C.style_brows(width=0.026, dz=-0.2, inner=-0.04, outer=0.02, xs=0.7)


def stripes(pivot_name, side, mat, n=6):
    """Anéis das listras da manga ao longo do braço (ombro > cotovelo > punho), presos ao pivô do braço."""
    sh = Vector((0.3 * side, 0.0, -0.08))
    el = Vector((0.56 * side, -0.07, -0.25))
    wr = Vector((0.72 * side, -0.1, -0.38))
    for i in range(n):
        u = 0.12 + 0.82 * i / (n - 1)
        p = sh.lerp(el, u / 0.5) if u <= 0.5 else el.lerp(wr, (u - 0.5) / 0.5)
        d = (el - sh) if u <= 0.5 else (wr - el)
        ring = Z.torus(f"Stripe{side}_{i}", p, 0.125 - 0.02 * u, 0.017, mat)
        ring.rotation_euler = d.normalized().to_track_quat("Z", "Y").to_euler()
        T.outlined(ring, 0.008)
        Z.parent_keep(ring, Z.RIG[pivot_name])


def build(loop):
    C.clear_scene()
    M = C.effect_materials(
        iris=("#07101c", "#8fd2ff", "#3a9ce0", "#14345e"),
        brow="#c9a437",
        lash="#4a3410",
    )
    M.update(
        skin=T.toon("Skin", SKIN, shade=0.84, light=1.03),
        cheek=T.toon("Cheek", "#f4a79c", shade=0.9, light=1.0),
        hairc=T.toon("Hair", "#f7de5c", shade=0.78, light_color="#fff6a8", steps=(0.3, 0.85), gain=0.6),
        shirt=T.toon("ShirtBlack", "#2c2c30", shade=0.6, light=1.35),
        sleeve=T.toon("SleeveWhite", "#e6e7ec", shade=0.72, light=1.0),
        stripe=T.toon("Stripe", "#9496a2", shade=0.8, light=1.0),
        denim=T.toon("SkirtBlue", "#2a47c4", shade=0.55, light=1.25),
        belt=T.toon("BeltOrange", "#d5560f", shade=0.6, light=1.12),
        gold=T.toon("BuckleGold", "#ffcf1f", shade=0.6, light=1.1),
        pants=T.toon("Leggings", "#0d1630", shade=0.6, light=1.5),
        boot=T.toon("BootBrown", "#92441a", shade=0.55, light=1.2),
        boot_dark=T.toon("BootBrownDark", "#5a2c0b", shade=0.7, light=1.0),
    )

    # Regata preta (ombros estreitos), saia azul curta e cinto laranja com fivela dourada.
    torso = Z.catmull([(0.0, 0.1), (0.27, 0.1), (0.37, 0.0), (0.36, -0.18), (0.31, -0.34), (0.3, -0.5), (0.0, -0.53)])
    T.lathe("Shirt", torso, M["shirt"], flat_y=0.7)
    T.ball("Neckline", (0, 0.03, 0.09), (0.2, 0.14, 0.05), M["skin"], line=0.01)
    skirt = Z.catmull([(0.0, -0.4), (0.33, -0.4), (0.39, -0.52), (0.42, -0.68), (0.0, -0.68)])
    T.lathe("Skirt", skirt, M["denim"], flat_y=0.78, line=0.016)
    T.lathe("Belt", Z.catmull([(0.3, -0.36), (0.34, -0.4), (0.34, -0.46), (0.31, -0.5)]), M["belt"], flat_y=0.7, line=0.012)
    T.ball("Buckle", (0, -0.28, -0.43), (0.09, 0.03, 0.065), M["gold"], line=0.01)

    # Mangas compridas brancas com listras cinza e mãos de pele; pernas de legging e botas altas marrons.
    T.arms(loop, M["sleeve"], M["sleeve"], M["skin"], bicep=0.1, forearm=0.085, wrist=0.075, fist=True)
    stripes("arm", -1, M["stripe"])
    stripes("arm_r", 1, M["stripe"])
    T.legs(loop, M["pants"], M["boot"], x=0.14, top=-0.6, knee=-1.2, foot=-1.75, thigh=0.12, ankle=0.1, shoe_scale=(0.15, 0.29, 0.12))
    T.boots(M["boot"], M["boot_dark"], x=0.14, top=-1.3, foot=-1.75, radius=0.14)

    T.ball("Neck", (0, 0.02, 0.0), (0.09, 0.09, 0.13), M["skin"], line=0.012)
    T.head("Head", M["skin"])
    T.ears(M["skin"], z=0.45, size=(0.05, 0.065, 0.09))
    for side in (-1, 1):
        T.ball(f"Earring{side}", (side * 0.33, -0.01, 0.34), (0.025, 0.025, 0.04), M["gold"], line=0.008)
        Z.decal(f"Cheek{side}", side * 0.26, 0.3, (0.05, 0.012, 0.03), M["cheek"], lift=-0.004)
    T.nose(M["skin"], z=0.37, size=(0.022, 0.028, 0.028))

    # Cabelo loiro liso e curto até o queixo: capa, laterais retas, franja repartida e nuca reta.
    T.ball("HairCap", (0, 0.06, 0.58), (0.355, 0.335, 0.27), M["hairc"], line=0.016, segments=40, rings=20)
    T.ball("HairBack", (0, 0.19, 0.3), (0.35, 0.18, 0.3), M["hairc"], line=0.014)
    for side in (-1, 1):
        T.ball(f"HairSide{side}", (side * 0.32, 0.04, 0.32), (0.065, 0.18, 0.3), M["hairc"], line=0.012)
        T.blade(f"Fringe{side}", (side * 0.1, -0.24, 0.8), (side * 0.3, -0.29, 0.5), 0.1, 0.04, M["hairc"], bend=(side * 0.02, -0.02, 0.0), line=0.01)
    T.blade("FringeMid", (0.0, -0.26, 0.82), (-0.06, -0.3, 0.62), 0.07, 0.035, M["hairc"], line=0.01)
    return M


T.install()
F.install(ki="#ffe27a", aura="#ffc21a")
C.run(build, SKIN, "#f47a6e", "#bcd98a", cam=(-0.3, 10.3))
