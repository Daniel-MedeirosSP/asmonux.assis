"""Gera a skin "Calavera" em 3D, modelada a partir da referência da catrina (2dAvator/caveira_rosto.jpg).

Rosto de caveira de açúcar (órbitas pretas com contorno dourado, olhos azuis, nariz escuro, boca costurada,
flores e pontos coloridos), cabelo preto longo repartido ao meio, cempasúchis grandes nas laterais, brincos
turquesa, xale verde-escuro com bordado dourado sobre o corpete vermelho-alaranjado, colar de contas com
pingente turquesa e saia longa. Usa as peças de desenho de toon_common.py (não o boneco do Zéfiro).

Uso (headless):
    blender -b --factory-startup --python scripts/blender/build_calavera_skin.py -- \
        --out src/avatars/skins/calavera --blend assets/blender/calavera.blend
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

BONE = "#f6f0e1"

# Crânio de rosto largo nas maçãs e queixo fino; olhos grandes dentro das órbitas.
T.set_head((0.0, 0.0, 0.42), (0.37, 0.34, 0.43), jaw=0.5)
Z.EYE_X, Z.EYE_Z, Z.EYE_R = 0.15, 0.47, (0.07, 0.064, 0.082)
Z.MOUTH_Z, Z.NOSE_Z = 0.15, 0.36
C.style_brows(width=0.018, dz=-0.2, inner=0.0, outer=-0.012, xs=0.75)

TORSO = Z.catmull([(0.0, 0.1), (0.27, 0.1), (0.38, 0.0), (0.37, -0.18), (0.31, -0.34), (0.3, -0.5), (0.0, -0.53)])
SKIRT = Z.catmull([(0.0, -0.42), (0.31, -0.42), (0.38, -0.6), (0.5, -1.0), (0.6, -1.4), (0.66, -1.72), (0.0, -1.72)])
TORSO_FLAT, SKIRT_FLAT = 0.72, 0.85


def front_y(z):
    """Y da frente do vestido na altura z (para pôr colar e faixas rente ao tecido)."""
    if z > -0.42:
        return -C.radius_at(TORSO, z) * TORSO_FLAT
    return -C.radius_at(SKIRT, z) * SKIRT_FLAT


def flower(prefix, center, r, normal, M):
    """Cempasúchi: três voltas de pétalas achatadas (de fora para dentro) e o miolo, deitadas segundo a normal."""
    n = Vector(normal).normalized()
    u = n.cross(Vector((0, 0, 1)))
    if u.length < 1e-3:
        u = Vector((1, 0, 0))
    u.normalize()
    v = n.cross(u)
    c = Vector(center)
    layers = [(9, 0.62, 0.0, 0.44, 0.24, M["orange_dark"]), (7, 0.4, 0.12, 0.36, 0.22, M["orange"]), (5, 0.17, 0.22, 0.26, 0.2, M["orange_light"])]
    for li, (count, rad, h, size, thick, mat) in enumerate(layers):
        for i in range(count):
            a = 2 * math.pi * i / count + li * 0.5
            p = c + (u * math.cos(a) + v * math.sin(a)) * (r * rad) + n * (r * h)
            petal = T.ball(f"{prefix}P{li}_{i}", p, (r * size, r * size, r * thick), mat, line=0.008, segments=16, rings=8)
            C.facing(petal, n)
    core = T.ball(f"{prefix}Core", c + n * (r * 0.3), (r * 0.16, r * 0.16, r * 0.12), M["yellow"], line=0.006, segments=12, rings=6)
    C.facing(core, n)


def build(loop):
    C.clear_scene()
    M = C.effect_materials(
        iris=("#06121c", "#8fd8ff", "#2b9ad8", "#0d3558"),
        brow="#e3a91e",
        mouth="#2a0f12",
        tongue="#e0527a",
        teeth=BONE,
        lash="#1a1210",
    )
    t = T.toon
    M.update(
        skin=t("Skull", BONE, shade=0.82, light=1.02),
        socket=t("Socket", "#0a0709", shade=0.9, light=1.0),
        hairc=t("Hair", "#0c0b16", shade=0.75, light_color="#3a4768", steps=(0.3, 0.9), gain=0.5),
        teal=t("Shawl", "#0f4a52", shade=0.5, light=1.3),
        dress=t("Dress", "#d8431f", shade=0.55, light=1.15),
        gold_t=t("GoldTrim", "#f0b429", shade=0.6, light=1.1),
        orange=t("Marigold", "#ff8a1f", shade=0.6, light=1.1),
        orange_dark=t("MarigoldDark", "#e0600f", shade=0.6, light=1.05),
        orange_light=t("MarigoldLight", "#ffb23f", shade=0.7, light=1.05),
        yellow=t("MarigoldCore", "#ffd23f", shade=0.7, light=1.0),
        leaf=t("Leaf", "#2f8f3a", shade=0.55, light=1.15),
        turq=t("Turquoise", "#25b8c8", shade=0.6, light=1.15),
        pink=t("Pink", "#e8438f", shade=0.6, light=1.1),
        purple=t("Purple", "#7a3fd0", shade=0.6, light=1.1),
        shoe=t("Shoe", "#1a1822", shade=0.6, light=1.2),
    )
    gold = M["gold_t"]

    # Corpete vermelho-alaranjado, cinto dourado e saia longa com barra bordada.
    T.lathe("Bodice", TORSO, M["dress"], flat_y=TORSO_FLAT)
    T.lathe("Skirt", SKIRT, M["dress"], flat_y=SKIRT_FLAT, line=0.016)
    T.lathe("Belt", Z.catmull([(0.29, -0.4), (0.33, -0.45), (0.33, -0.55), (0.3, -0.6)]), gold, flat_y=TORSO_FLAT, line=0.012)
    T.outlined(Z.torus("HemTrim", (0, 0, -1.66), 0.645, 0.04, gold, scale=(1, SKIRT_FLAT, 1)), 0.012)
    T.outlined(Z.torus("HemTeal", (0, 0, -1.52), 0.62, 0.05, M["teal"], scale=(1, SKIRT_FLAT, 1)), 0.012)
    for side in (-1, 1):
        T.ball(f"Shoe{side}", (side * 0.2, -0.42, -1.77), (0.12, 0.2, 0.07), M["shoe"], line=0.012)

    # Xale verde-escuro sobre os ombros, com duas faixas caindo na frente e friso dourado.
    T.ball("Shawl", (0, 0.02, -0.04), (0.47, 0.27, 0.17), M["teal"], line=0.016)
    for side in (-1, 1):
        zs = (0.02, -0.3, -0.7, -1.2)
        path = [(side * 0.17, front_y(z) - 0.03, z) for z in zs]
        T.loft(f"ShawlPanel{side}", path, [0.1, 0.1, 0.115, 0.13], [0.03, 0.03, 0.035, 0.035], M["teal"], wide=(1, 0, 0), segments=14, line=0.012)
        edge = [(side * 0.075, front_y(z) - 0.055, z) for z in zs]
        T.loft(f"ShawlEdge{side}", edge, [0.016] * 4, [0.016] * 4, gold, wide=(1, 0, 0), segments=8, line=0.006)

    # Colar de contas laranja com pingente turquesa emoldurado em ouro.
    n = 9
    for i in range(n):
        u = -1 + 2 * i / (n - 1)
        z = -0.04 - 0.13 * (1 - u * u)
        T.ball(f"Bead{i}", (0.22 * u, front_y(z) - 0.065, z), (0.035, 0.035, 0.035), M["orange_dark"], line=0.006, segments=12, rings=6)
    T.ball("PendantGold", (0, front_y(-0.2) - 0.07, -0.24), (0.085, 0.02, 0.1), gold, line=0.008)
    T.ball("Pendant", (0, front_y(-0.2) - 0.085, -0.24), (0.062, 0.02, 0.078), M["turq"], line=0.006)

    # Braços de manga verde com punhos dourados; mãos de osso.
    T.arms(loop, M["teal"], M["teal"], M["skin"], band=gold, bicep=0.12, forearm=0.1, wrist=0.09, fist=True)

    # Pescoço, crânio, orelhas e as marcas da caveira de açúcar.
    T.ball("Neck", (0, 0.02, 0.0), (0.1, 0.1, 0.14), M["skin"], line=0.012)
    T.head("Head", M["skin"])
    T.ears(M["skin"], z=0.45, size=(0.05, 0.065, 0.09))
    for side in (-1, 1):
        x = side * Z.EYE_X
        Z.decal(f"Socket{side}", x, Z.EYE_Z, (0.125, 0.03, 0.118), M["socket"], lift=-0.012)
        C.dots_ring(f"Trim{side}_", x, Z.EYE_Z, 0.138, 0.13, 18, 0.0105, [gold], lift=0.002)
        C.dots_ring(f"Petal{side}_", x, Z.EYE_Z, 0.18, 0.165, 11, 0.017, [M["pink"], M["turq"], M["purple"]], phase=side * 0.3, lift=0.0)
        Z.decal(f"CheekFlower{side}", side * 0.27, 0.27, (0.055, 0.014, 0.055), M["pink"], lift=0.0)
        Z.decal(f"CheekCenter{side}", side * 0.27, 0.27, (0.022, 0.014, 0.022), M["yellow"], lift=0.008)
        Z.decal(f"CheekDot{side}", side * 0.3, 0.2, (0.016, 0.012, 0.016), M["turq"], lift=0.0)
    Z.decal("Nose", 0, 0.36, (0.042, 0.016, 0.06), M["socket"], lift=0.0)
    Z.decal("ChinFlower", 0, 0.04, (0.05, 0.014, 0.04), M["orange"], lift=0.0)
    Z.decal("ChinCore", 0, 0.04, (0.02, 0.014, 0.016), M["turq"], lift=0.008)
    # Boca costurada: linha até as bochechas e pontos cruzando.
    Z.face_stroke("StitchLine", [(-0.27, MOUTH_Z_S), (0.0, MOUTH_Z_S - 0.01), (0.27, MOUTH_Z_S)], 0.006, M["socket"], lift=0.004)
    for i in range(11):
        x = -0.225 + i * 0.045
        Z.decal(f"Stitch{i}", x, MOUTH_Z_S - 0.01 * (1 - abs(x) / 0.27), (0.007, 0.012, 0.034), M["socket"], lift=0.006)
    # Testa: coração rosa, gotas turquesa e laranja na linha do cabelo.
    Z.decal("ForeheadHeart", 0, 0.72, (0.04, 0.014, 0.045), M["pink"], lift=0.002)
    Z.decal("ForeheadCore", 0, 0.72, (0.016, 0.014, 0.018), M["yellow"], lift=0.008)
    for i in range(7):
        x = -0.2 + 0.0667 * i
        Z.decal(f"Forehead{i}", x, 0.81 - 1.6 * x * x, (0.016, 0.012, 0.016), [M["turq"], M["orange"]][i % 2], lift=0.002)
    for side in (-1, 1):
        Z.decal(f"ForeheadPetal{side}", side * 0.11, 0.7, (0.025, 0.012, 0.04), M["turq"], lift=0.002)

    # Cabelo preto longo repartido ao meio, caindo pelos ombros, com mechas na frente.
    T.ball("HairCap", (0, 0.1, 0.6), (0.385, 0.34, 0.3), M["hairc"], line=0.016, segments=40, rings=20)
    T.ball("HairBack", (0, 0.2, 0.15), (0.41, 0.2, 0.7), M["hairc"], line=0.014)
    for side in (-1, 1):
        T.blade(f"Part{side}", (side * 0.02, -0.2, 0.88), (side * 0.33, -0.17, 0.5), 0.1, 0.035, M["hairc"], bend=(side * 0.03, -0.02, 0.05), line=0.01)
        path = [(side * 0.37, -0.02, 0.5), (side * 0.4, -0.08, 0.15), (side * 0.37, -0.2, -0.25), (side * 0.31, -0.25, -0.65)]
        T.loft(f"HairLock{side}", path, [0.08, 0.1, 0.1, 0.05], [0.07, 0.08, 0.08, 0.04], M["hairc"], segments=14, line=0.012)
        # Brincos turquesa pendurados na frente do cabelo.
        T.ball(f"EarStud{side}", (side * 0.37, -0.1, 0.36), (0.022, 0.02, 0.022), gold, line=0.006, segments=12, rings=6)
        T.ball(f"Earring{side}", (side * 0.37, -0.1, 0.26), (0.032, 0.02, 0.068), M["turq"], line=0.008, segments=14, rings=8)

    # Cempasúchis grandes nas laterais da cabeça, com folhas.
    for side in (-1, 1):
        flower(f"FlowerA{side}", (side * 0.5, -0.08, 0.64), 0.22, (side, -0.75, 0.25), M)
        flower(f"FlowerB{side}", (side * 0.5, -0.08, 0.36), 0.15, (side, -0.6, 0.0), M)
        flower(f"FlowerC{side}", (side * 0.34, -0.14, 0.9), 0.11, (side * 0.4, -0.6, 0.7), M)
        T.blade(f"LeafA{side}", (side * 0.55, -0.02, 0.5), (side * 0.78, -0.02, 0.62), 0.05, 0.015, M["leaf"], bend=(0, 0, 0.06), line=0.008)
        T.blade(f"LeafB{side}", (side * 0.56, -0.02, 0.36), (side * 0.78, -0.02, 0.22), 0.05, 0.015, M["leaf"], bend=(0, 0, -0.05), line=0.008)
    return M


MOUTH_Z_S = Z.MOUTH_Z + 0.0
T.install()
C.run(build, BONE, "#f2a08c", "#c9dca0", cam=(-0.3, 10.3))
