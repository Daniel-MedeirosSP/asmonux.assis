"""Gera a skin "Bento" em 3D: garoto de corpo inteiro, em estilo de animação 3D de cinema (personagem original).

Cabeça grande e olhos enormes e expressivos, cabelo com topete, moletom amarelo, calça jeans e tênis
vermelhos. Humores e rotinas (café, almoço, jantar, água, working) vêm do build_zefiro_skin.py.

Uso (headless):
    blender -b --factory-startup --python scripts/blender/build_bento_skin.py -- \
        --out src/avatars/skins/bento --blend assets/blender/bento.blend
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
import skin_common as C  # noqa: E402

SKIN = "#f2b48c"
# Olhos enormes (marca do estilo) e um pouco mais afastados.
Z.EYE_X, Z.EYE_Z, Z.EYE_R = 0.25, 0.6, (0.155, 0.13, 0.2)


def build(loop):
    C.clear_scene()
    m = Z.material
    M = C.effect_materials(
        iris=("#0b0705", "#9a6a35", "#4a2a12", "#1f1008"),
        brow="#4a2c1a",
        lash="#2a1810",
    )
    M.update(
        skin=m("Skin", SKIN, rough=0.45, sss=0.3),
        cheek=m("Cheek", "#f08a80", rough=0.55, sss=0.2),
        hair=M["hair"],
        hairc=m("HairBrown", "#5a3320", rough=0.6, sheen=0.4),
        shirt=m("Hoodie", "#f2a31f", rough=0.65, sheen=0.4),
        shirt_dark=m("HoodieDark", "#d98812", rough=0.7, sheen=0.4),
        jeans=m("Jeans", "#2f5fa8", rough=0.7, sheen=0.3),
        shoe=m("Sneaker", "#d93a2b", rough=0.45, coat=0.3),
        white=M["white"],
        emblem=m("Emblem", "#fffaf0", rough=0.5),
    )

    # Moletom: corpo arredondado, gola e estrela no peito. Calça jeans e tênis (as pernas balançam).
    profile = Z.catmull([(0.0, 0.08), (0.3, 0.08), (0.4, -0.04), (0.44, -0.25), (0.42, -0.5), (0.0, -0.53)])
    Z.lathe("Hoodie", profile, M["shirt"])
    Z.torus("Collar", (0, 0, 0.06), 0.28, 0.07, M["shirt_dark"])
    Z.torus("HemBand", (0, 0, -0.5), 0.42, 0.045, M["shirt_dark"])
    Z.star("Emblem", (0, -C.radius_at(profile, -0.2) - 0.005, -0.2), 0.11, 0.05, 0.04, M["emblem"], rot=(math.pi / 2, 0, 0))
    C.arms(loop, M["shirt"], M["skin"], cuff=M["shirt_dark"], sleeve_radii=(0.12, 0.14, 0.15), cuff_major=0.15, cuff_minor=0.04)
    C.legs(loop, M["jeans"], M["shoe"], x=0.16, top=-0.48, knee=-0.85, foot=-1.2, radius=0.115, shoe_scale=(0.17, 0.28, 0.12))

    # Cabeça grande, orelhas, nariz e bochechas.
    Z.ellipsoid("Neck", (0, 0.02, 0.0), (0.13, 0.12, 0.12), M["skin"])
    Z.ellipsoid("Head", Z.HEAD_C, Z.HEAD_R, M["skin"], segments=48, rings=24)
    for side in (-1, 1):
        Z.ellipsoid(f"Ear{side}", (side * 0.6, 0.03, 0.5), (0.075, 0.1, 0.13), M["skin"])
        Z.decal(f"Cheek{side}", side * 0.4, 0.38, (0.09, 0.012, 0.06), M["cheek"], lift=-0.004)
    Z.ellipsoid("Nose", (0, Z.face_y(0, 0.46) + 0.025, 0.46), (0.075, 0.065, 0.07), M["skin"])

    # Cabelo castanho: capa atrás e em cima, topete na frente e uma mecha rebelde.
    Z.ellipsoid("HairCap", (0, 0.12, 0.88), (0.64, 0.55, 0.4), M["hairc"], segments=40, rings=20)
    tuft = Z.ellipsoid("HairTuft", (0.1, -0.34, 1.05), (0.2, 0.11, 0.2), M["hairc"])
    tuft.rotation_euler = (0.0, math.radians(-30), 0.0)
    Z.drive(tuft, "rotation_euler", 1, f"-0.52+0.06*{loop.sin(1, 0.5)}")
    Z.ellipsoid("HairSide-1", (-0.5, 0.0, 0.88), (0.15, 0.2, 0.22), M["hairc"])
    Z.ellipsoid("HairSide1", (0.5, 0.0, 0.88), (0.15, 0.2, 0.22), M["hairc"])
    cowlick = Z.tube("Cowlick", [(0.0, 0.1, 1.2), (-0.05, 0.1, 1.34), (-0.16, 0.1, 1.42)], [0.07, 0.05, 0.015], M["hairc"], segments=12)
    Z.drive(cowlick, "rotation_euler", 1, f"0.08*{loop.sin(1, 1.2)}")
    return M


C.run(build, SKIN, "#f47a6e", "#bcd98a", cam=(-0.05, 8.2))
