"""Gera a skin "Príncipe" em 3D, modelada a partir da referência do Vegeta (2dAvator/Vegeta_anime_profile.webp).

Macacão azul-marinho sem manga, braços nus e fortes, luvas e botas brancas com biqueira dourada, cabelo em chama
com a testa alta em "M". Usa as peças de desenho de toon_common.py (não o boneco do Zéfiro).

Uso (headless):
    blender -b --factory-startup --python scripts/blender/build_principe_skin.py -- \
        --out src/avatars/skins/principe --blend assets/blender/principe.blend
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

import build_zefiro_skin as Z  # noqa: E402
import fighter_common as F  # noqa: E402
import skin_common as C  # noqa: E402
import toon_common as T  # noqa: E402

SKIN = "#f2bb8d"

# Cabeça angulosa, queixo marcado, olhos pequenos e furiosos.
T.set_head((0.0, 0.0, 0.42), (0.36, 0.34, 0.43), jaw=0.5)
Z.EYE_X, Z.EYE_Z, Z.EYE_R = 0.135, 0.46, (0.07, 0.064, 0.08)
Z.MOUTH_Z = 0.16
C.tilt_lids(13, open_more=20)
C.style_brows(width=0.05, dz=-0.25, inner=-0.06, outer=0.02, xs=0.7)

# Cabelo em chama (mesmo espaço do Solar; encolhido por fit() para a cabeça menor).
FLAMES = [
    ((-0.48, 0.04, 0.95), (-0.95, 0.0, 1.7), 0.2),
    ((-0.32, 0.02, 1.05), (-0.62, 0.0, 2.12), 0.22),
    ((-0.12, 0.0, 1.1), (-0.15, 0.0, 2.38), 0.22),
    ((0.1, 0.0, 1.1), (0.24, 0.0, 2.32), 0.22),
    ((0.3, 0.02, 1.05), (0.64, 0.0, 2.02), 0.22),
    ((0.46, 0.04, 0.95), (0.92, 0.0, 1.62), 0.2),
    ((0.0, 0.3, 1.0), (0.06, 0.38, 1.95), 0.2),
]


def fit(items, k=0.72, old_c=0.55, new_c=0.42):
    f = lambda p: (p[0] * k, p[1] * k, new_c + (p[2] - old_c) * k)
    return [(f(b), f(t), w * k) for b, t, w in items]


FLAMES = fit(FLAMES)


def build(loop):
    C.clear_scene()
    M = C.effect_materials(
        iris=("#07050a", "#1e1a22", "#0f0c12", "#07050a"),
        brow="#0c0a0e",
        lash="#0c0a0e",
    )
    M.update(
        skin=T.toon("Skin", SKIN, shade=0.8, light=1.04),
        hairc=T.toon("Hair", "#0c0c10", shade=0.8, light_color="#44464e", steps=(0.3, 0.9), gain=0.5),
        suit=T.toon("SuitNavy", "#14456b", shade=0.55, light=1.25),
        glove=T.toon("GloveWhite", "#f2f2f4", shade=0.72, light=1.0),
        gold=T.toon("ToeGold", "#e3a91e", shade=0.6, light=1.12),
    )

    # Tronco de regata justa: ombros largos e cintura fina; golas e cós em azul-marinho.
    torso = Z.catmull([(0.0, 0.1), (0.3, 0.1), (0.44, 0.0), (0.44, -0.18), (0.36, -0.36), (0.32, -0.5), (0.0, -0.53)])
    T.lathe("Suit", torso, M["suit"], flat_y=0.7)
    T.ball("Collar", (0, 0.03, 0.09), (0.26, 0.16, 0.06), M["suit"], line=0.01)
    T.ball("Waist", (0, 0.0, -0.5), (0.34, 0.25, 0.06), M["suit"], line=0.01)

    # Braços nus e musculosos; luvas brancas cobrindo o antebraço (munhequeira grossa) e punhos fechados.
    T.arms(loop, M["skin"], M["skin"], M["glove"], band=M["glove"], bicep=0.14, forearm=0.105, wrist=0.095, fist=True)

    # Macacão justo, botas brancas altas e biqueira dourada.
    T.legs(loop, M["suit"], M["glove"], x=0.16, top=-0.46, knee=-1.15, foot=-1.75, thigh=0.16, ankle=0.15, shoe_scale=(0.17, 0.3, 0.12))
    T.boots(M["glove"], M["glove"], x=0.16, top=-1.3, foot=-1.75, radius=0.15)
    for side in (-1, 1):
        toe = T.ball(f"Toe{side}", (side * 0.17, -0.33, -1.84), (0.14, 0.1, 0.085), M["gold"], line=0.012)
        Z.parent_keep(toe, Z.RIG["hips"][side])

    T.ball("Neck", (0, 0.02, 0.0), (0.12, 0.11, 0.14), M["skin"], line=0.012)
    T.head("Head", M["skin"])
    T.ears(M["skin"], z=0.45, size=(0.055, 0.07, 0.095))
    T.nose(M["skin"], z=0.37, size=(0.028, 0.033, 0.033))

    # Cabelo: capa jogada para trás (deixa a testa alta à mostra), chamas altas, costeletas e bico de viúva.
    T.ball("HairCap", (0, 0.11, 0.6), (0.37, 0.33, 0.27), M["hairc"], line=0.016, segments=40, rings=20)
    for i, (b, t, w) in enumerate(FLAMES):
        T.blade(f"Flame{i}", b, t, w, w * 0.55, M["hairc"])
    T.blade("Peak", (0.0, -0.2, 0.74), (0.0, -0.28, 0.58), 0.07, 0.04, M["hairc"], line=0.01)
    for side in (-1, 1):
        T.blade(f"Temple{side}", (side * 0.3, -0.1, 0.72), (side * 0.34, -0.2, 0.34), 0.07, 0.045, M["hairc"], line=0.01)
        T.blade(f"Brow{side}Hair", (side * 0.14, -0.17, 0.74), (side * 0.2, -0.24, 0.6), 0.06, 0.035, M["hairc"], line=0.01)
    return M


T.install()
F.install(ki="#9fd8ff", aura="#5fb6ff")
C.run(build, SKIN, "#f47a6e", "#bcd98a", cam=(-0.3, 10.3))
