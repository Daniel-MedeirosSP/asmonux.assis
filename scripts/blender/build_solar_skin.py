"""Gera a skin "Solar" em 3D, modelada a partir da referência do Goku (2dAvator/Goku.webp).

Não usa o boneco do Zéfiro: cabeça com queixo, tronco largo, braços com músculo, cabelo em mechas de
desenho, gi cruzado, faixa e botas. Só o esqueleto (ombros, quadris) e o fluxo de render são os do molde, para
as rotinas e as atividades de combate (fighter_common.py) funcionarem.

Uso (headless):
    blender -b --factory-startup --python scripts/blender/build_solar_skin.py -- \
        --out src/avatars/skins/solar --blend assets/blender/solar.blend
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

SKIN = "#f7cfb0"

# Cabeça mais estreita e com queixo (a do Goku não é uma bola); olhos pequenos e rasgados.
# Proporção de corpo inteiro (~4 cabeças): cabeça pequena em relação ao tronco e pernas longas.
T.set_head((0.0, 0.0, 0.42), (0.36, 0.34, 0.42), jaw=0.42)
Z.EYE_X, Z.EYE_Z, Z.EYE_R = 0.14, 0.46, (0.07, 0.064, 0.08)
Z.MOUTH_Z = 0.16
C.tilt_lids(10, open_more=18)
C.style_brows(width=0.04, dz=-0.25, inner=-0.04, outer=0.02, xs=0.7)

# (raiz, ponta, largura) das mechas: uma grande que cai para a esquerda, uma alta no meio e as laterais.
SPIKES = [
    ((-0.38, 0.02, 0.98), (-1.35, -0.05, 1.12), 0.27),
    ((-0.3, 0.02, 1.02), (-0.95, -0.02, 1.62), 0.24),
    ((-0.12, 0.0, 1.06), (-0.34, -0.06, 1.98), 0.22),
    ((0.08, 0.0, 1.06), (0.3, -0.12, 1.75), 0.2),
    ((0.28, 0.02, 1.02), (0.92, -0.05, 1.5), 0.22),
    ((0.4, 0.04, 0.95), (1.22, 0.0, 1.0), 0.22),
    ((-0.3, 0.3, 0.98), (-0.78, 0.5, 1.28), 0.2),
    ((0.3, 0.3, 0.98), (0.8, 0.5, 1.24), 0.2),
]
BANGS = [
    ((-0.3, -0.34, 1.0), (-0.42, -0.58, 0.62), 0.12),
    ((-0.04, -0.38, 1.05), (-0.02, -0.66, 0.68), 0.12),
    ((0.24, -0.34, 1.0), (0.4, -0.56, 0.64), 0.12),
]


def fit(items, k=0.72, old_c=0.55, new_c=0.42):
    """Encolhe as mechas (feitas para uma cabeça maior) em torno do centro da cabeça."""
    f = lambda p: (p[0] * k, p[1] * k, new_c + (p[2] - old_c) * k)
    return [(f(b), f(t), w * k) for b, t, w in items]


SPIKES, BANGS = fit(SPIKES), fit(BANGS)


def build(loop):
    C.clear_scene()
    M = C.effect_materials(
        iris=("#07050a", "#1c1410", "#0e0906", "#07050a"),
        brow="#0c0a0e",
        lash="#0c0a0e",
    )
    M.update(
        skin=T.toon("Skin", SKIN, shade=0.82, light=1.04),
        hairc=T.toon("Hair", "#0c0c10", shade=0.8, light_color="#44464e", steps=(0.3, 0.9), gain=0.5),
        gi=T.toon("GiOrange", "#ff5f00", shade=0.52, light=1.08),
        gi_deep=T.toon("GiDeep", "#c64a00", shade=0.5, light=1.05),
        under=T.toon("UnderBlue", "#0b2f9c", shade=0.55, light=1.2),
        belt=T.toon("BeltBlue", "#1747e0", shade=0.55, light=1.15),
        boot=T.toon("BootBlue", "#0b2bbd", shade=0.55, light=1.2),
        trim=T.toon("BootYellow", "#ffd116", shade=0.6, light=1.0),
        boot_black=T.toon("BootBlack", "#0b0a14", shade=0.7, light=1.0),
        wrist=T.toon("WristBlue", "#1747e0", shade=0.55, light=1.15),
    )

    # Tronco: peito largo e cintura estreita (V), gi cruzado com decote em V, camisa azul por baixo e faixa larga.
    torso = Z.catmull([(0.0, 0.1), (0.3, 0.1), (0.46, 0.0), (0.45, -0.18), (0.38, -0.36), (0.33, -0.5), (0.0, -0.53)])
    T.lathe("Gi", torso, M["gi"], flat_y=0.72)
    T.ball("Undershirt", (0, -0.3, -0.1), (0.15, 0.06, 0.16), M["under"], line=0.01)
    T.blade("LapelL", (-0.17, -0.33, 0.07), (0.04, -0.37, -0.4), 0.085, 0.035, M["gi"], line=0.012)
    T.blade("LapelR", (0.17, -0.34, 0.07), (-0.04, -0.34, -0.4), 0.085, 0.035, M["gi_deep"], line=0.012)
    T.ball("Collar", (0, 0.03, 0.09), (0.25, 0.16, 0.06), M["under"], line=0.01)
    T.lathe("Sash", Z.catmull([(0.37, -0.33), (0.41, -0.4), (0.41, -0.5), (0.37, -0.58)]), M["belt"], flat_y=0.72, line=0.014)
    T.blade("SashTail1", (0.2, -0.3, -0.5), (0.3, -0.3, -0.88), 0.06, 0.03, M["belt"], line=0.01)
    T.blade("SashTail2", (0.12, -0.31, -0.52), (0.14, -0.31, -0.92), 0.05, 0.03, M["belt"], line=0.01)

    # Braços nus com munhequeiras azuis e mangas curtas da camisa azul.
    T.arms(loop, M["skin"], M["skin"], M["skin"], band=M["wrist"], sleeve_cap=M["under"], bicep=0.135, forearm=0.1, wrist=0.085, fist=True)

    # Calça laranja larga, botas azuis altas com friso amarelo.
    T.legs(loop, M["gi"], M["boot"], x=0.16, top=-0.46, knee=-1.15, foot=-1.75, thigh=0.16, ankle=0.15, shoe_scale=(0.17, 0.3, 0.12))
    T.boots(M["boot"], M["trim"], x=0.16, top=-1.3, foot=-1.75, radius=0.15)

    # Cabeça com queixo, orelhas, nariz pequeno e pescoço grosso.
    T.ball("Neck", (0, 0.02, 0.0), (0.12, 0.11, 0.14), M["skin"], line=0.012)
    T.head("Head", M["skin"])
    T.ears(M["skin"], z=0.45, size=(0.055, 0.07, 0.095))
    T.nose(M["skin"], z=0.37, size=(0.028, 0.033, 0.033))

    # Cabelo: capa preta e mechas largas de desenho, com a franja caindo na testa.
    T.ball("HairCap", (0, 0.06, 0.58), (0.385, 0.36, 0.3), M["hairc"], line=0.016, segments=40, rings=20)
    for i, (b, t, w) in enumerate(SPIKES):
        T.blade(f"Spike{i}", b, t, w, w * 0.55, M["hairc"])
    for i, (b, t, w) in enumerate(BANGS):
        T.blade(f"Bang{i}", b, t, w, w * 0.5, M["hairc"], line=0.012)
    for side in (-1, 1):
        T.blade(f"Side{side}", (side * 0.33, -0.08, 0.62), (side * 0.36, -0.14, 0.24), 0.07, 0.045, M["hairc"], line=0.012)
    return M


T.install()
F.install(ki="#7fd6ff", aura="#ffb800")
C.run(build, SKIN, "#f47a6e", "#bcd98a", cam=(-0.3, 10.3))
