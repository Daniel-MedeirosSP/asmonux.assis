"""Atividades de combate para skins de lutadores: chi (explosão de energia), kick (chutes), fight (socos)
e dragon_ball (esferas do dragão girando em volta).

Uso (antes de C.run): `F.install(ki="#7fd6ff", aura="#ffd34d")`. O build do personagem precisa chamar
`C.arms(..., animate_right=True)` e `C.legs(...)` para os dois braços e as pernas poderem golpear.
As quatro atividades entram em Z.ACTIVITIES, então o render normal gera chi.webp, kick.webp, fight.webp e
dragon_ball.webp ao lado dos humores e das rotinas.
"""

import math
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__)) if "__file__" in globals() else os.path.abspath("scripts/blender")
if HERE not in sys.path:
    sys.path.insert(0, HERE)

import bpy  # noqa: E402,F401
from mathutils import Quaternion, Vector  # noqa: E402

import build_zefiro_skin as Z  # noqa: E402

FIGHT_ACTIVITIES = ["chi", "kick", "fight", "dragon_ball"]
SHOULDER_R = Vector((0.3, 0.0, -0.08))
HAND_R = Vector((0.8, -0.14, -0.45))
CFG = {"ki": "#7fd6ff", "aura": "#ffd34d"}


# --------------------------------------------------------------------------- utilidades


def glow(name, color, strength=3.0, alpha=1.0):
    m = Z.material(name, color, rough=0.4, emission=strength)
    if alpha < 1.0:
        Z.principled(m).inputs["Alpha"].default_value = alpha
        if hasattr(m, "surface_render_method"):
            m.surface_render_method = "BLENDED"
        m.use_backface_culling = False
    return m


def pose(shoulder, hand_rest, target):
    """(posição do ombro, rotação) que leva a mão a `target`; se o braço não alcança, o ombro avança."""
    v = Vector(target) - shoulder
    rest = hand_rest - shoulder
    pivot = shoulder + v * max(0.0, 1 - rest.length / v.length)
    return pivot, rest.rotation_difference(Vector(target) - pivot)


def put_arms(rig, fr, target_l, target_r):
    pl = pose(Z.SHOULDER_L, Z.HAND_L, target_l)
    pr = pose(SHOULDER_R, HAND_R, target_r)
    Z.key(rig["arm"], fr, location=pl[0], rotation_quaternion=pl[1])
    Z.key(rig["arm_r"], fr, location=pr[0], rotation_quaternion=pr[1])


def pulse(fr, center, half):
    return Z.smoothstep(0.0, 1.0, max(0.0, 1 - abs(fr - center) / half))


def face(eyes, fr, loop, look=(0.0, -0.02, 1.0), rest=-34.0):
    """Olhar fixo e franzido, com uma piscada perto do fim do loop."""
    lids = [(1, rest), (36, rest), (37, Z.LID_CLOSED), (39, Z.LID_CLOSED), (41, rest), (loop.n + 1, rest)]
    Z.bake_face(eyes, fr, Z.curve(fr, lids), look)


def spike(name, base, tip, radius, mat, bend=(0.0, 0.0, 0.0)):
    """Mecha de cabelo pontuda: tubo que afina da raiz até a ponta (bend desloca o meio do caminho)."""
    b, t = Vector(base), Vector(tip)
    mid = (b + t) / 2 + Vector(bend)
    return Z.tube(name, [b, mid, t], [radius, radius * 0.72, radius * 0.06], mat, segments=10)


def burst(name, loc=(0, 0, 0), outer=0.3):
    """Estrela de impacto que o bake faz crescer e sumir (escala ~0 quando não há golpe)."""
    st = Z.star(f"{name}Star", (0, 0, 0), outer, outer * 0.42, 0.03, glow(f"{name}Mat", "#fff3a0", 4.0), points=8)
    root = Z.group(name, [st], loc)
    root.scale = (0.001,) * 3
    return root, st


def aura(prefix, mat, loop, n=9, phase=0.0):
    """Chamas de energia atrás do personagem (meia-lua), crescendo e encolhendo."""
    obs = []
    for i in range(n):
        a = math.pi * i / (n - 1)
        x, y = 0.95 * math.cos(a), 0.12 + 0.55 * math.sin(a)
        h = 0.62 + 0.2 * (i % 2)
        ob = Z.ellipsoid(f"{prefix}Flame{i}", (x, y, -0.25 + 0.1 * (i % 2)), (0.13, 0.09, h), mat)
        ob.rotation_euler = (0.0, 0.3 * x, 0.0)
        Z.drive_scale(ob, f"0.88+0.2*{loop.sin(3, i * 1.7 + phase)}")
        obs.append(ob)
    return obs


def ball_stars(n):
    if n == 1:
        return [(0.0, 0.0)]
    ring = 6 if n == 7 else n
    pts = [(0.0, 0.0)] if n == 7 else []
    for i in range(ring):
        a = math.pi / 2 + 2 * math.pi * i / ring
        pts.append((0.5 * math.cos(a), 0.5 * math.sin(a)))
    return pts


# --------------------------------------------------------------------------- objetos das atividades


def build_fight_props(M, loop, P):
    ki_core = glow("KiCore", "#ffffff", 6.0)
    ki_halo = glow("KiHalo", CFG["ki"], 3.5, alpha=0.5)
    aura_mat = glow("Aura", CFG["aura"], 5.0, alpha=0.6)

    # chi: bola de energia entre as mãos, com brilho, faíscas girando e chamas de aura atrás.
    parts = [
        Z.ellipsoid("ChiCore", (0, 0, 0), (1, 1, 1), ki_core),
        Z.ellipsoid("ChiHalo", (0, 0, 0), (1.5, 1.5, 1.5), ki_halo),
    ]
    for i in range(8):
        a = 2 * math.pi * i / 8
        st = Z.star(f"ChiSpark{i}", (2.0 * math.cos(a), 0, 2.0 * math.sin(a)), 0.4, 0.15, 0.1, ki_core)
        Z.drive(st, "rotation_euler", 1, f"frame*{Z.f(2 * math.pi / 5 * 2 / loop.n)}")
        Z.drive_scale(st, f"0.7+0.4*{loop.sin(2, i * 0.8)}")
        parts.append(st)
    ball = Z.group("ChiRig", parts, (0.0, -0.7, -0.2))
    ball.scale = (0.1,) * 3
    P["chi"] = [ball, *parts, *aura("chi", aura_mat, loop)]

    # kick: um impacto por perna.
    kick = []
    for side in (1, -1):
        root, st = burst(f"KickBurst{side}", outer=0.3)
        kick += [root, st]
        P.setdefault("_kick", {})[side] = root
    P["kick"] = kick

    # fight: um impacto por punho.
    fight = []
    for side in (1, -1):
        root, st = burst(f"FistBurst{side}", outer=0.3)
        fight += [root, st]
        P.setdefault("_fight", {})[side] = root
    P["fight"] = fight

    # dragon_ball: sete esferas laranja com estrelas vermelhas giram em volta, com a aura atrás.
    orange = Z.material("DragonBall", "#ff9a1f", rough=0.25, coat=0.7, sss=0.2, emission=0.35)
    red = Z.material("DragonStar", "#d1241c", rough=0.4)
    r = 0.2
    db = [*aura("db", aura_mat, loop, phase=1.1)]
    for i in range(7):
        phase = 2 * math.pi * i / 7
        parts = [Z.ellipsoid(f"DBall{i}", (0, 0, 0), (r, r, r), orange)]
        for j, (x, z) in enumerate(ball_stars(i + 1)):
            y = -r * math.sqrt(max(0.0, 1 - x * x - z * z)) - 0.002
            parts.append(Z.star(f"DStar{i}_{j}", (x * r, y, z * r), 0.07, 0.03, 0.02, red))
        root = Z.group(f"DBallRig{i}", parts)
        Z.drive(root, "location", 0, f"1.05*{loop.cos(1, phase)}")
        Z.drive(root, "location", 1, f"-0.15+0.55*{loop.sin(1, phase)}")
        Z.drive(root, "location", 2, f"-0.12+0.12*{loop.sin(2, phase)}")
        db += [root, *parts]
    P["dragon_ball"] = db

    for name in FIGHT_ACTIVITIES:
        for ob in P[name]:
            ob.hide_render = ob.hide_viewport = True


def build_fight_faces(M, F):
    """Sobrancelhas e boca de cada atividade de combate."""
    teeth = lambda name: Z.decal(name, 0, Z.MOUTH_Z + 0.05, (0.09, 0.012, 0.022), M["teeth"], lift=0.007)
    grit = lambda name, w=0.16: Z.decal(name, 0, Z.MOUTH_Z, (w, 0.014, 0.07), M["mouth"])
    F["chi"] = Z.brows("chiBrow", M, inner_dz=-0.09, outer_dz=0.04, z=0.83) + [grit("chiMouth", 0.11), teeth("chiTeeth")]
    F["kick"] = Z.brows("kickBrow", M, inner_dz=-0.08, outer_dz=0.04, z=0.83) + [Z.face_stroke("kickMouth", Z.arc(0, Z.MOUTH_Z, 0.2, 0.025), 0.026, M["mouth"])]
    F["fight"] = Z.brows("fightBrow", M, inner_dz=-0.07, outer_dz=0.03, z=0.84) + [grit("fightMouth", 0.13), teeth("fightTeeth")]
    F["dragon_ball"] = Z.brows("dbBrow", M, z=0.87) + [
        Z.decal("dbMouth", 0, Z.MOUTH_Z - 0.01, (0.15, 0.016, 0.09), M["mouth"]),
        Z.decal("dbTongue", 0, Z.MOUTH_Z - 0.055, (0.08, 0.012, 0.035), M["tongue"], lift=0.007),
        Z.decal("dbTeeth", 0, Z.MOUTH_Z + 0.05, (0.1, 0.012, 0.025), M["teeth"], lift=0.007),
    ]
    for name in FIGHT_ACTIVITIES:
        for ob in F[name]:
            ob.hide_render = ob.hide_viewport = True


# --------------------------------------------------------------------------- animação (bake)

GUARD_L = Vector((-0.3, -0.62, 0.1))
GUARD_R = Vector((0.3, -0.62, 0.02))


def bake_chi(rig, eyes, P, loop):
    ball = P["chi"][0]
    for fr in range(1, loop.n + 1):
        ph = 2 * math.pi * (fr - 1) / loop.n
        s = 0.15 + 0.08 * (0.5 - 0.5 * math.cos(ph))
        jit = 0.012 * math.sin(9 * ph)
        z = -0.2 + 0.02 * math.sin(2 * ph)
        put_arms(rig, fr, (-0.3, -0.62 + jit, z), (0.3, -0.62 - jit, z))
        Z.key(ball, fr, scale=(s, s, s))
        face(eyes, fr, loop)


EXT = {
    1: [(1, 0.0), (4, 0.0), (12, 1.0), (17, 1.0), (23, 0.0), (49, 0.0)],
    -1: [(1, 0.0), (26, 0.0), (34, 1.0), (39, 1.0), (45, 0.0), (49, 0.0)],
}
HIT = {1: 14.5, -1: 36.5}


def bake_kick(rig, eyes, P, loop):
    cfg = rig["leg_cfg"]
    reach = (cfg["top"] - cfg["foot"] + 0.07) * 1.15
    bal_l, bal_r = Vector((-0.9, -0.12, 0.15)), Vector((0.9, -0.12, 0.15))
    for fr in range(1, loop.n + 1):
        ph = 2 * math.pi * (fr - 1) / loop.n
        ext = {s: Z.curve(fr, EXT[s]) for s in (1, -1)}
        bob = Vector((0, 0, 0.03 * math.sin(2 * ph)))
        put_arms(rig, fr, GUARD_L.lerp(bal_l, ext[1]) + bob, GUARD_R.lerp(bal_r, ext[-1]) + bob)
        for side in (1, -1):
            hip = rig["hips"][side]
            ang = math.radians(-side * 82 * ext[side])
            hip.rotation_euler[1] = ang
            hip.keyframe_insert("rotation_euler", index=1, frame=fr)
            pos = Vector((side * cfg["x"] - side * reach * abs(math.sin(ang)) * -1, -0.12, cfg["top"] - reach * math.cos(ang)))
            root = P["_kick"][side]
            s = 1.3 * pulse(fr, HIT[side], 3.5) ** 2 + 0.001
            Z.key(root, fr, location=pos + Vector((side * 0.12, 0, 0)), scale=(s, s, s))
        face(eyes, fr, loop, look=(0.03 * (ext[1] - ext[-1]), -0.02, 1.0))


PUNCH = {1: (0.85, -0.45, 0.0), -1: (-0.85, -0.45, 0.0)}
PUNCH_AT = {1: (6, 22, 38), -1: (14, 30, 46)}


def bake_fight(rig, eyes, P, loop):
    for fr in range(1, loop.n + 1):
        ph = 2 * math.pi * (fr - 1) / loop.n
        bob = Vector((0, 0, 0.03 * math.sin(4 * ph)))
        p = {s: max(pulse(fr, c, 3.5) for c in PUNCH_AT[s]) for s in (1, -1)}
        tl = GUARD_L.lerp(Vector(PUNCH[-1]), p[-1]) + bob
        tr = GUARD_R.lerp(Vector(PUNCH[1]), p[1]) + bob
        put_arms(rig, fr, tl, tr)
        for side, tip in ((1, tr), (-1, tl)):
            s = 1.5 * p[side] ** 3 + 0.001
            Z.key(P["_fight"][side], fr, location=tip + Vector((side * 0.16, -0.14, 0.05)), scale=(s, s, s))
        face(eyes, fr, loop, look=(0.02 * (p[1] - p[-1]), -0.02, 1.0))


def bake_dragon_ball(rig, eyes, P, loop):
    lids = [(1, Z.LID_REST), (36, Z.LID_REST), (37, Z.LID_CLOSED), (39, Z.LID_CLOSED), (41, Z.LID_REST), (loop.n + 1, Z.LID_REST)]
    up_l, down_l = Vector((-0.62, -0.2, 0.45)), Vector((-0.7, -0.3, -0.4))
    up_r, down_r = Vector((0.62, -0.2, 0.45)), Vector((0.7, -0.3, -0.4))
    for fr in range(1, loop.n + 1):
        ph = 2 * math.pi * (fr - 1) / loop.n
        t = 0.5 - 0.5 * math.cos(ph)
        put_arms(rig, fr, up_l.lerp(down_l, t), down_r.lerp(up_r, t))
        Z.bake_face(eyes, fr, Z.curve(fr, lids), (0.03 * math.sin(ph), 0.0, 1.0))


BAKERS = {"chi": bake_chi, "kick": bake_kick, "fight": bake_fight, "dragon_ball": bake_dragon_ball}


# --------------------------------------------------------------------------- instalação


def install(ki="#7fd6ff", aura="#ffd34d"):
    """Liga as atividades de combate no fluxo do build_zefiro_skin (chamar antes de C.run)."""
    CFG.update(ki=ki, aura=aura)
    orig_props, orig_faces = Z.build_props, Z.build_activity_faces
    orig_bake, orig_reset = Z.bake_activity, Z.reset_rig

    def props(M, loop):
        P = orig_props(M, loop)
        build_fight_props(M, loop, P)
        return P

    def faces(M):
        F = orig_faces(M)
        build_fight_faces(M, F)
        for name in FIGHT_ACTIVITIES:
            if name not in Z.ACTIVITIES:
                Z.ACTIVITIES.append(name)
        return F

    def bake(name, rig, eyes, P, F, loop):
        if name in BAKERS:
            BAKERS[name](rig, eyes, P, loop)
        else:
            orig_bake(name, rig, eyes, P, F, loop)

    def reset(rig, eyes):
        orig_reset(rig, eyes)
        arm_r = rig.get("arm_r")
        if arm_r:
            arm_r.animation_data_clear()
            arm_r.location = SHOULDER_R
            arm_r.rotation_quaternion = (1, 0, 0, 0)
        for hip in rig.get("hips", {}).values():
            if hip.animation_data:
                hip.animation_data.action = None
            hip.rotation_euler[1] = 0.0

    Z.build_props, Z.build_activity_faces, Z.bake_activity, Z.reset_rig = props, faces, bake, reset
