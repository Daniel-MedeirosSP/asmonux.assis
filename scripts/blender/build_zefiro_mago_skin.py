"""Gera a skin "Zéfiro" em 3D, modelada a partir da referência do mago de capuz (2dAvator/zefiros.webp).

Mago de manto marrom-avermelhado até o chão, capuz que cobre a testa, manto curto sobre os ombros com friso
dourado, cinto de couro com bolsa, mangas largas em sino e cajado escuro com orbe vermelho brilhante.
Usa as peças de desenho de toon_common.py. O build_zefiro_skin.py continua sendo o molde (expressões, rotinas,
cena e render) que as outras skins importam; este script só troca o personagem.

Uso (headless):
    blender -b --factory-startup --python scripts/blender/build_zefiro_mago_skin.py -- \
        --out src/avatars/skins/zefiro --blend assets/blender/zefiro.blend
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
import toon_common as T  # noqa: E402

SKIN = "#e2bd9a"

T.set_head((0.0, 0.0, 0.42), (0.34, 0.32, 0.4), jaw=0.38)
Z.EYE_X, Z.EYE_Z, Z.EYE_R = 0.135, 0.46, (0.062, 0.058, 0.076)
Z.MOUTH_Z, Z.NOSE_Z = 0.15, 0.34
C.tilt_lids(6)
C.style_brows(width=0.02, dz=-0.2, inner=-0.012, outer=0.0, xs=0.75)

TORSO = Z.catmull([(0.0, 0.1), (0.3, 0.1), (0.42, 0.0), (0.44, -0.3), (0.42, -0.5), (0.0, -0.53)])
ROBE = Z.catmull([(0.0, -0.42), (0.43, -0.42), (0.5, -0.8), (0.6, -1.3), (0.7, -1.72), (0.0, -1.72)])
TORSO_FLAT, ROBE_FLAT = 0.74, 0.85


def front_y(z):
    """Y da frente do manto na altura z (cinto, bordado e fecho ficam rente ao tecido)."""
    if z > -0.42:
        return -C.radius_at(TORSO, z) * TORSO_FLAT
    return -C.radius_at(ROBE, z) * ROBE_FLAT


def build(loop):
    C.clear_scene()
    M = C.effect_materials(
        iris=("#0b0a0a", "#c98b4a", "#7a4a22", "#2a160a"),
        brow="#3a2216",
        lash="#2a1810",
    )
    t = T.toon
    M.update(
        skin=t("Skin", SKIN, shade=0.78, light=1.05),
        robe=t("Robe", "#7a3a22", shade=0.5, light=1.12),
        robe_dark=t("RobeDark", "#4a2316", shade=0.55, light=1.05),
        mantle=t("Mantle", "#3b2418", shade=0.55, light=1.15),
        hood=t("Hood", "#4e2a1b", shade=0.5, light=1.1),
        leather=t("Leather", "#2e1c12", shade=0.6, light=1.2),
        trim=t("Trim", "#c8923a", shade=0.6, light=1.15),
        wood=t("Wood", "#2c1a10", shade=0.6, light=1.25),
        orb=Z.material("Orb", "#e0112b", rough=0.25, emission=1.2),
    )

    # Manto longo até o chão com bordado central escuro, barra com friso e pontas dos sapatos.
    T.lathe("Torso", TORSO, M["robe"], flat_y=TORSO_FLAT)
    T.lathe("Robe", ROBE, M["robe"], flat_y=ROBE_FLAT, line=0.016)
    zs = (0.0, -0.4, -0.9, -1.45, -1.7)
    T.loft("Panel", [(0, front_y(z) - 0.02, z) for z in zs], [0.085, 0.085, 0.1, 0.12, 0.13], [0.025] * 5, M["robe_dark"], wide=(1, 0, 0), segments=14, line=0.012)
    T.outlined(Z.torus("HemBand", (0, 0, -1.6), 0.67, 0.045, M["robe_dark"], scale=(1, ROBE_FLAT, 1)), 0.012)
    T.outlined(Z.torus("HemTrim", (0, 0, -1.68), 0.7, 0.025, M["trim"], scale=(1, ROBE_FLAT, 1)), 0.01)
    for side in (-1, 1):
        T.ball(f"Shoe{side}", (side * 0.2, -0.45, -1.77), (0.11, 0.2, 0.07), M["leather"], line=0.012)

    # Cinto de couro com fivela dourada e bolsa no quadril.
    T.lathe("Belt", Z.catmull([(0.43, -0.38), (0.455, -0.42), (0.455, -0.5), (0.43, -0.54)]), M["leather"], flat_y=TORSO_FLAT, line=0.012)
    T.ball("Buckle", (0, front_y(-0.46) - 0.02, -0.46), (0.06, 0.02, 0.05), M["trim"], line=0.008)
    T.ball("Pouch", (-0.34, front_y(-0.6) - 0.02, -0.62), (0.09, 0.06, 0.1), M["trim"], line=0.012)
    T.ball("PouchFlap", (-0.34, front_y(-0.6) - 0.05, -0.56), (0.095, 0.05, 0.05), M["leather"], line=0.01)

    # Manto curto sobre os ombros, em duas camadas, com friso dourado na gola e fecho no peito.
    T.ball("Mantle", (0, 0.02, -0.02), (0.52, 0.3, 0.17), M["mantle"], line=0.016)
    T.ball("MantleLow", (0, 0.03, -0.17), (0.48, 0.28, 0.12), M["mantle"], line=0.014)
    T.outlined(Z.torus("MantleTrim", (0, 0.0, 0.06), 0.33, 0.035, M["trim"], scale=(1, 0.8, 1)), 0.01)
    T.ball("Clasp", (0, front_y(-0.04) - 0.08, -0.06), (0.04, 0.02, 0.05), M["trim"], line=0.008)

    # Mangas largas em sino com punho escuro; a esquerda faz as rotinas e a direita segura o cajado.
    T.arms(loop, M["robe"], M["robe"], M["skin"], band=M["robe_dark"], bicep=0.15, forearm=0.17, wrist=0.15, fist=True, hand_scale=1.0, animate_right=False)

    # Cajado escuro com garra e orbe vermelho que pulsa, preso à mão direita.
    staff = T.loft("Staff", [(0.78, -0.14, -1.78), (0.8, -0.14, -0.45), (0.85, -0.14, 1.02)], [0.04, 0.042, 0.045], [0.04, 0.042, 0.045], M["wood"], wide=(1, 0, 0), segments=12, line=0.01)
    T.outlined(Z.torus("StaffClaw", (0.85, -0.14, 1.08), 0.085, 0.022, M["trim"], rot=(math.radians(90), 0, 0)), 0.008)
    orb = Z.ellipsoid("StaffOrb", (0.85, -0.14, 1.12), (0.1, 0.1, 0.1), M["orb"])
    Z.drive_scale(orb, f"1+0.12*{loop.sin(2)}")
    del staff

    # Pescoço, cabeça com queixo, nariz e capuz que cobre a testa e as laterais.
    T.ball("Neck", (0, 0.02, 0.0), (0.1, 0.1, 0.13), M["skin"], line=0.012)
    T.head("Head", M["skin"])
    T.nose(M["skin"], z=Z.NOSE_Z, size=(0.03, 0.036, 0.036))
    T.ball("Hood", (0, 0.16, 0.5), (0.44, 0.4, 0.5), M["hood"], line=0.016, segments=40, rings=20)
    T.ball("HoodBack", (0, 0.3, 0.0), (0.4, 0.22, 0.45), M["hood"], line=0.014)
    T.outlined(Z.torus("HoodRim", (0, -0.1, 0.18), 0.4, 0.045, M["hood"], scale=(1, 0.85, 1)), 0.01)
    return M


T.install()
C.run(build, SKIN, "#f47a6e", "#bcd98a", cam=(-0.2, 10.3))
