"""Gera a skin "Morango" em 3D: um morango com olhos grandes, braços e luvas brancas (personagem original).

O próprio morango é a cabeça (rosto sobre a fruta), com sementes amarelas, coroa de folhas balançando e
a ponta de baixo flutuando. Humores e rotinas (café, almoço, jantar, água, working) vêm do
build_zefiro_skin.py.

Uso (headless):
    blender -b --factory-startup --python scripts/blender/build_morango_skin.py -- \
        --out src/avatars/skins/morango --blend assets/blender/morango.blend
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

BERRY = "#e5233b"
# O morango inteiro é a cabeça: mais alta e larga que a do Zéfiro.
Z.HEAD_C, Z.HEAD_R = (0.0, 0.0, 0.55), (0.68, 0.62, 0.72)
Z.EYE_X, Z.EYE_Z, Z.EYE_R = 0.23, 0.62, (0.14, 0.12, 0.18)


# O corpo é um pouco mais largo que a base da fruta, para esconder a emenda entre as duas.
BODY_PROFILE = Z.catmull([(0.0, 0.3), (0.6, 0.22), (0.63, 0.05), (0.54, -0.2), (0.4, -0.5), (0.21, -0.78), (0.0, -0.95)])


def head_point(theta, phi):
    cx, cy, cz = Z.HEAD_C
    rx, ry, rz = Z.HEAD_R
    p = Vector((cx + rx * math.sin(theta) * math.cos(phi), cy + ry * math.sin(theta) * math.sin(phi), cz + rz * math.cos(theta)))
    n = Vector(((p.x - cx) / rx**2, (p.y - cy) / ry**2, (p.z - cz) / rz**2))
    return p, n


def seed(name, p, n, mat):
    ob = Z.ellipsoid(name, p + n.normalized() * 0.004, (0.03, 0.03, 0.016), mat, segments=10, rings=6)
    return C.facing(ob, n)


def build(loop):
    C.clear_scene()
    m = Z.material
    M = C.effect_materials(
        iris=("#0b0705", "#6b3a1d", "#2c160a", "#1a0d06"),
        brow="#5a1018",
        mouth="#5a0f1a",
        tongue="#ff7aa5",
        lash="#2a0a10",
    )
    M.update(
        skin=m("Berry", BERRY, rough=0.32, coat=0.6, sss=0.25),
        seed=m("Seed", "#ffe08a", rough=0.5),
        leaf=m("Leaf", "#2f9e44", rough=0.55, sss=0.2),
        leaf_dark=m("LeafDark", "#237a35", rough=0.6),
        glove=m("Glove", "#fbfbff", rough=0.5),
        cheek=m("Cheek", "#ff8aa0", rough=0.55),
        nose=m("BerryNose", "#b5172d", rough=0.4),
    )

    # Parte de baixo do morango: afina até a ponta, que flutua (sem pernas).
    profile = BODY_PROFILE
    robe = Z.lathe("BerryBody", profile, M["skin"])
    Z.animate_robe(robe, loop)

    # Cabeça/fruta, rosto e sementes.
    Z.ellipsoid("Head", Z.HEAD_C, Z.HEAD_R, M["skin"], segments=48, rings=24)
    for side in (-1, 1):
        Z.decal(f"Cheek{side}", side * 0.4, 0.4, (0.085, 0.012, 0.055), M["cheek"], lift=-0.004)
    Z.ellipsoid("Nose", (0, Z.face_y(0, 0.5) + 0.02, 0.5), (0.06, 0.05, 0.055), M["nose"])

    for theta in [math.radians(a) for a in (28, 52, 76, 100, 124)]:
        count = max(4, int(14 * math.sin(theta)))
        for k in range(count):
            phi = 2 * math.pi * (k + 0.5 * (theta > 1.0)) / count
            p, n = head_point(theta, phi)
            if p.y < 0 and abs(p.x) < 0.52 and 0.12 < p.z < 1.0:
                continue
            seed(f"Seed{theta:.2f}_{k}", p, n, M["seed"])
    for z, count in ((-0.08, 6), (-0.3, 5), (-0.52, 4), (-0.72, 3)):
        r = C.radius_at(BODY_PROFILE, z)
        for k in range(count):
            a = 2 * math.pi * (k + 0.5 * (z < -0.2)) / count + math.pi / 2
            n = Vector((math.cos(a), math.sin(a), 0.25))
            seed(f"BodySeed{z:.2f}_{k}", Vector((r * math.cos(a), r * 0.95 * math.sin(a), z)), n, M["seed"])

    # Coroa de folhas (balançam) e cabinho.
    for i in range(7):
        a = 2 * math.pi * i / 7
        d = Vector((math.cos(a) * 0.9, math.sin(a) * 0.9, 0.38))
        pos = Vector((0.0, 0.0, 1.26)) + d * 0.2
        leaf = Z.ellipsoid(f"Leaf{i}", pos, (0.27, 0.1, 0.025), M["leaf"] if i % 2 else M["leaf_dark"])
        leaf.rotation_mode = "QUATERNION"
        leaf.rotation_quaternion = d.to_track_quat("X", "Z")
        Z.drive_scale(leaf, f"1+0.06*{loop.sin(1, i * 0.9)}")
    Z.tube("Stem", [(0.0, 0.0, 1.22), (0.02, 0.0, 1.38), (0.07, 0.0, 1.52)], [0.055, 0.045, 0.04], M["leaf_dark"], segments=12)

    # Braços finos da própria cor do morango, com luvas brancas.
    C.arms(loop, M["skin"], M["glove"], sleeve_radii=(0.09, 0.1, 0.12))
    return M


C.run(build, BERRY, "#ff6a1a", "#9ac46a")
