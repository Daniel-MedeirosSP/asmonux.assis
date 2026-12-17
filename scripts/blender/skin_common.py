"""Peças comuns às skins que reaproveitam o rosto do Zéfiro (olhos, sobrancelhas, boca, efeitos dos humores
e rotinas do dia, incluindo "working").

Cada skin só modela o corpo e define os materiais; o resto (expressões, rotinas, cena, render e WebP)
vem de build_zefiro_skin.py. Uso: ver build_calavera_skin.py, build_morango_skin.py e build_bento_skin.py.
"""

import math
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__)) if "__file__" in globals() else os.path.abspath("scripts/blender")
if HERE not in sys.path:
    sys.path.insert(0, HERE)

import bpy  # noqa: E402
from mathutils import Vector  # noqa: E402

import build_zefiro_skin as Z  # noqa: E402


def clear_scene():
    for ob in list(bpy.data.objects):
        bpy.data.objects.remove(ob)


def effect_materials(
    iris,
    eye_white="#fbfbff",
    eye_emission=0.0,
    brow="#5a3424",
    mouth="#6b1420",
    tongue="#f07aa8",
    teeth="#fdfdfd",
    lash="#2a1810",
):
    """Materiais que o rosto, as expressões e as rotinas do Zéfiro esperam encontrar em M."""
    m = Z.material
    return {
        "white": m("EyeWhite", eye_white, rough=0.12, coat=1.0, sss=0.1, emission=eye_emission),
        "iris": Z.iris_material("Iris", *iris),
        "shine": m("Shine", "#ffffff", emission=3.0),
        "lash": m("Lash", lash, rough=0.6),
        "line": m("Brow", brow, rough=0.7),
        "mouth": m("Mouth", mouth, rough=0.55),
        "tongue": m("Tongue", tongue, rough=0.4, sss=0.2),
        "teeth": m("Teeth", teeth, rough=0.25, coat=0.5),
        "gold": m("Gold", "#f2b01e", rough=0.28, metal=1.0),
        "glow": m("Glow", "#ffe14d", rough=0.3, emission=2.5),
        "spark": m("Spark", "#a5f3fc", rough=0.3, emission=2.0),
        "tear": m("Tear", "#7cc4ff", rough=0.05, coat=1.0, emission=0.4),
        "red": m("Red", "#e5383b", rough=0.4, sss=0.2),
        "steam": m("Steam", "#e8edf5", rough=0.9, sheen=0.5),
        "bolt": m("Bolt", "#facc15", rough=0.3, emission=2.2),
        "sweat": m("Sweat", "#8fdcff", rough=0.05, coat=1.0, emission=0.3),
        "thermo": m("Thermo", "#f1f5f9", rough=0.2, coat=1.0),
        "hair": m("Bubble", "#f3f5fa", rough=0.75, sheen=0.6),
    }


def facing(ob, normal):
    """Gira o objeto para que o eixo Z local aponte para `normal` (flores e folhas deitadas na superfície)."""
    ob.rotation_mode = "QUATERNION"
    ob.rotation_quaternion = Vector(normal).normalized().to_track_quat("Z", "Y")
    return ob


def dots_ring(prefix, cx, cz, rx, rz, n, r, mats, lift=0.006, phase=0.0):
    """Anel de bolinhas deitadas no rosto (enfeite de caveira, sardas)."""
    for i in range(n):
        a = phase + 2 * math.pi * i / n
        Z.decal(f"{prefix}{i}", cx + rx * math.cos(a), cz + rz * math.sin(a), (r, 0.012, r), mats[i % len(mats)], lift=lift)


def arms(loop, sleeve, hand, cuff=None, sleeve_radii=(0.13, 0.15, 0.19), cuff_major=0.17, cuff_minor=0.035, animate_right=False):
    """
    Braço esquerdo (gira no ombro nas rotinas, a mão flutua de leve) e braço direito parado.
    Com animate_right, o direito também ganha um pivô no ombro (Z.RIG["arm_r"]), para golpes e gestos com as duas mãos.
    Registra o braço em Z.RIG e devolve a mão direita.
    """
    arm = Z.empty("ArmPivotL", Z.SHOULDER_L)
    arm.rotation_mode = "QUATERNION"
    sleeve_l = Z.tube("SleeveL", [tuple(Z.SHOULDER_L), (-0.55, -0.05, -0.25), (-0.72, -0.1, -0.38)], list(sleeve_radii), sleeve)
    hand_l = Z.ellipsoid("HandL", tuple(Z.HAND_L), (0.12, 0.12, 0.12), hand)
    parts = [sleeve_l, hand_l]
    if cuff:
        parts.append(Z.torus("CuffL", (-0.72, -0.1, -0.38), cuff_major, cuff_minor, cuff, rot=(0, math.radians(-50), 0)))
    for ob in parts:
        Z.parent_keep(ob, arm)
    Z.drive(hand_l, "location", 2, f"{Z.f(hand_l.location.z)}+0.015*{loop.sin(1, 2.0)}")

    sleeve_r = Z.tube("SleeveR", [(0.3, 0, -0.08), (0.55, -0.05, -0.25), (0.72, -0.1, -0.38)], list(sleeve_radii), sleeve)
    parts_r = [sleeve_r]
    if cuff:
        parts_r.append(Z.torus("CuffR", (0.72, -0.1, -0.38), cuff_major, cuff_minor, cuff, rot=(0, math.radians(50), 0)))
    hand_r = Z.ellipsoid("HandR", (0.8, -0.14, -0.45), (0.12, 0.12, 0.12), hand)
    parts_r.append(hand_r)
    if animate_right:
        arm_r = Z.empty("ArmPivotR", (0.3, 0.0, -0.08))
        arm_r.rotation_mode = "QUATERNION"
        for ob in parts_r:
            Z.parent_keep(ob, arm_r)
        Z.RIG["arm_r"] = arm_r

    Z.RIG.update(arm=arm, hand=hand_l, hand_z=hand_l.location.z, hand_drivers=list(hand_l.animation_data.drivers))
    return hand_r


def legs(loop, leg_mat, shoe_mat, x=0.15, top=-0.5, knee=-0.8, foot=-1.08, radius=0.07, shoe_scale=(0.15, 0.22, 0.1)):
    """Duas pernas que balançam devagar, alternadas, a partir do quadril; com sapatos."""
    Z.RIG["leg_cfg"] = dict(x=x, top=top, foot=foot)
    for i, side in enumerate((-1, 1)):
        hip = Z.empty(f"Hip{side}", (side * x, 0.0, top))
        Z.RIG.setdefault("hips", {})[side] = hip
        lx = side * (x + 0.01)
        leg = Z.tube(f"Leg{side}", [(side * x, 0.0, top), (lx, -0.03, knee), (lx, -0.02, foot)], [radius] * 3, leg_mat, segments=16)
        shoe = Z.ellipsoid(f"Shoe{side}", (lx, -0.09, foot - 0.07), shoe_scale, shoe_mat)
        for ob in (leg, shoe):
            Z.parent_keep(ob, hip)
        Z.drive(hip, "rotation_euler", 0, f"0.14*{loop.sin(1, i * math.pi)}")


def boots(boot_mat, trim_mat, x=0.15, top=-1.0, foot=-1.2, radius=0.1):
    """Botas altas presas ao quadril (acompanham o balanço e os chutes), com um friso opcional no cano."""
    for side in (-1, 1):
        lx = side * (x + 0.01)
        shaft = Z.tube(
            f"Boot{side}",
            [(lx, -0.03, top), (lx, -0.025, (top + foot) / 2), (lx, -0.02, foot)],
            [radius + 0.012] * 3,
            boot_mat,
            segments=16,
        )
        Z.parent_keep(shaft, Z.RIG["hips"][side])
        if trim_mat:
            trim = Z.torus(f"BootTrim{side}", (lx, -0.03, top), radius + 0.015, 0.032, trim_mat)
            Z.parent_keep(trim, Z.RIG["hips"][side])


def fingers(hand, mat, side, n=4, length=2.0, thick=0.26, fan=0.4, base=(0.8, -0.1, -0.6)):
    """Dedos longos (elipsoides finos) presos à mão, abertos em leque; side=-1 é a mão esquerda da tela."""
    d0 = Vector((side * base[0], base[1], base[2])).normalized()
    for i in range(n):
        a = (i - (n - 1) / 2) * fan
        d = Vector((d0.x * math.cos(a) + d0.z * math.sin(a), d0.y, -d0.x * math.sin(a) + d0.z * math.cos(a)))
        ob = Z.ellipsoid(f"Finger{hand.name}{i}", d * (0.7 + length / 2), (thick, thick * 0.8, length / 2), mat)
        facing(ob, d)
        ob.parent = hand


def style_brows(width=0.024, dz=0.0, inner=0.0, outer=0.0, xs=1.0):
    """Sobrancelhas mais grossas e inclinadas (inner < 0 franze; vale para todos os humores e rotinas)."""

    def brows(prefix, M, inner_dz=0.0, outer_dz=0.0, z=0.84, lift_right=0.0):
        obs = []
        i_dz, o_dz, zz = inner_dz + inner, outer_dz + outer, z + dz
        for side in (-1, 1):
            lift = lift_right if side > 0 else 0.0
            pts = [(side * 0.1 * xs, zz + i_dz), (side * 0.22 * xs, zz + 0.03 + (i_dz + o_dz) / 2 + lift), (side * 0.34 * xs, zz + o_dz + lift)]
            obs.append(Z.face_stroke(f"{prefix}Brow{side}", pts, width, M["line"]))
        return obs

    Z.brows = brows


def tilt_lids(deg, open_more=0.0):
    """Inclina as pálpebras de todos os humores (olhar mais rasgado) e abre/fecha o repouso."""
    for mood, (angle, tilt) in list(Z.LIDS.items()):
        Z.LIDS[mood] = (angle + open_more, tilt + deg)
    Z.LID_REST = Z.LIDS["idle"][0]


def radius_at(profile, z):
    """Raio de um perfil [(raio, z), ...] (o de lathe) na altura z; para pôr botões e bolsos na superfície."""
    for (r0, z0), (r1, z1) in zip(profile, profile[1:]):
        if z0 != z1 and min(z0, z1) <= z <= max(z0, z1):
            return r0 + (r1 - r0) * (z - z0) / (z1 - z0)
    return profile[-1][0]


def run(build_fn, skin, skin_angry, skin_nauseous, cam=None):
    """
    Troca o personagem do Zéfiro pelo desta skin e roda o fluxo normal (expressões, rotinas, render, .blend).
    cam = (altura do alvo, distância) reenquadra a câmera para personagens de corpo inteiro.
    """
    Z.SKIN, Z.SKIN_ANGRY, Z.SKIN_NAUSEOUS = skin, skin_angry, skin_nauseous
    Z.build = build_fn
    if cam:
        original = Z.setup_scene

        def setup(size, loop, fps):
            original(size, loop, fps)
            target_z, dist = cam
            target = Vector((0.08, 0.0, target_z))
            az, el = math.radians(-14), math.radians(7)
            ob = bpy.data.objects["Cam"]
            ob.location = target + Vector((math.sin(az) * math.cos(el), -math.cos(az) * math.cos(el), math.sin(el))) * dist
            ob.rotation_euler = (target - ob.location).to_track_quat("-Z", "Y").to_euler()

        Z.setup_scene = setup
    Z.main()
