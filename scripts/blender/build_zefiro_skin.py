"""Gera a skin "Zéfiro" em 3D (mago estelar, personagem original do Asmonux.Assis).

Modela o personagem com materiais PBR (pele com subsurface, túnica de veludo, ouro metálico), luz de
três pontos e câmera em perspectiva. Para cada humor renderiza um loop curto — pálpebras que abrem e
fecham, barra da túnica ondulando, cauda e ponta do chapéu balançando, varinha e efeitos do humor — e
salva o loop como WebP animado transparente (<humor>.webp). Também renderiza as rotinas do dia
(coffee, lunch, dinner, water): tomando café, almoçando, jantando e bebendo água, piscando.

As animações usam só drivers de expressão simples e keyframes, então rodam com --factory-startup
(sem liberar scripts Python no .blend).

Uso (headless):
    blender -b --factory-startup --python scripts/blender/build_zefiro_skin.py -- \
        --out src/avatars/skins/zefiro --blend assets/blender/zefiro.blend [--size 384] [--frames 48] [--fps 16]
"""

import argparse
import math
import os
import shutil
import subprocess
import sys
import tempfile

import bpy
from mathutils import Quaternion, Vector

MOODS = [
    "idle",
    "listening",
    "thinking",
    "speaking",
    "smile",
    "cry",
    "angry",
    "nauseous",
    "flu",
    "migraine",
]

# Rotinas do dia (loops extras, escolhidos pelo app conforme o horário) e "working", que o app mostra
# enquanto processa um pedido.
ACTIVITIES = ["coffee", "lunch", "dinner", "water", "working"]

SKIN = "#f6c6a0"
SKIN_ANGRY = "#f47a6e"
SKIN_NAUSEOUS = "#bcd98a"

# Cabeça: elipsoide onde ficam olhos, boca e sobrancelhas.
HEAD_C = (0.0, 0.0, 0.55)
HEAD_R = (0.6, 0.57, 0.58)
EYE_X, EYE_Z = 0.22, 0.6
EYE_R = (0.125, 0.11, 0.155)
MOUTH_Z = 0.32
NOSE_Z = 0.48

# Pálpebra: ângulo de repouso (graus; mais negativo = mais aberta) e inclinação (V de raiva, caída de tristeza).
LIDS = {
    "idle": (-58, 0),
    "smile": (-48, 0),
    "listening": (-72, 0),
    "thinking": (-66, 0),
    "speaking": (-60, 0),
    "cry": (-42, -14),
    "angry": (-22, 16),
    "nauseous": (-6, 0),
    "flu": (-16, -6),
}
LID_CLOSED = 92
LID_REST = LIDS["idle"][0]

# Braço esquerdo (lado esquerdo da tela): gira no ombro para levar comida e bebida à boca.
SHOULDER_L = Vector((-0.3, 0.0, -0.08))
HAND_L = Vector((-0.8, -0.14, -0.45))
ARM_LEN = (HAND_L - SHOULDER_L).length
# Para onde as pupilas olham: (dx, dz) no mundo e escala da íris.
LOOK = {
    "idle": (0.0, 0.0, 1.0),
    "smile": (0.0, 0.01, 1.0),
    "listening": (-0.03, 0.0, 1.08),
    "thinking": (-0.035, 0.045, 1.0),
    "speaking": (0.0, -0.005, 1.0),
    "cry": (0.0, -0.02, 1.12),
    "angry": (0.0, 0.0, 0.8),
    "nauseous": (0.01, -0.03, 0.95),
    "flu": (0.0, -0.03, 1.0),
}


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    p = argparse.ArgumentParser()
    p.add_argument("--out", required=True)
    p.add_argument("--blend", default="")
    p.add_argument("--size", type=int, default=384)
    p.add_argument("--frames", type=int, default=48, help="quadros por loop")
    p.add_argument("--fps", type=int, default=16)
    p.add_argument("--quality", type=int, default=82, help="qualidade do WebP (0-100)")
    p.add_argument("--only", default="", help="humores/rotinas separados por vírgula")
    p.add_argument("--preview", default="", help="só estes quadros, como PNG (ex.: 1,20,44); não gera WebP")
    p.add_argument("--keep-frames", default="", help="pasta para guardar os PNGs de cada quadro")
    return p.parse_args(argv)


def hex_rgb(h):
    h = h.lstrip("#")
    return tuple(int(h[i : i + 2], 16) / 255 for i in (0, 2, 4))


def srgb_to_linear(c):
    return tuple(x / 12.92 if x <= 0.04045 else ((x + 0.055) / 1.055) ** 2.4 for x in c)


def smoothstep(e0, e1, x):
    t = min(max((x - e0) / (e1 - e0), 0.0), 1.0)
    return t * t * (3 - 2 * t)


def f(x):
    return f"{x:.5f}"


# --------------------------------------------------------------------------- materiais


def principled(m):
    return next(n for n in m.node_tree.nodes if n.type == "BSDF_PRINCIPLED")


def material(name, color, rough=0.5, metal=0.0, sheen=0.0, coat=0.0, sss=0.0, emission=0.0):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    b = principled(m)
    b.inputs["Base Color"].default_value = (*srgb_to_linear(hex_rgb(color)), 1)
    b.inputs["Roughness"].default_value = rough
    b.inputs["Metallic"].default_value = metal
    b.inputs["Sheen Weight"].default_value = sheen
    b.inputs["Coat Weight"].default_value = coat
    b.inputs["Subsurface Weight"].default_value = sss
    if sss:
        b.inputs["Subsurface Radius"].default_value = (1.0, 0.4, 0.25)
        b.inputs["Subsurface Scale"].default_value = 0.04
    if emission:
        b.inputs["Emission Color"].default_value = (*srgb_to_linear(hex_rgb(color)), 1)
        b.inputs["Emission Strength"].default_value = emission
    return m


def set_color(m, color):
    principled(m).inputs["Base Color"].default_value = (*srgb_to_linear(hex_rgb(color)), 1)


def iris_material(name, pupil, inner, outer, ring):
    """Íris em degradê radial (pupila, íris clara no centro, escura na borda, anel) pelas coordenadas do objeto."""
    m = material(name, inner, rough=0.12, coat=1.0)
    nt = m.node_tree
    b = principled(m)
    coords = nt.nodes.new("ShaderNodeTexCoord")
    flat = nt.nodes.new("ShaderNodeVectorMath")
    flat.operation = "MULTIPLY"
    flat.inputs[1].default_value = (1.0, 0.0, 1.0)
    radius = nt.nodes.new("ShaderNodeVectorMath")
    radius.operation = "LENGTH"
    ramp = nt.nodes.new("ShaderNodeValToRGB")
    nt.links.new(coords.outputs["Object"], flat.inputs[0])
    nt.links.new(flat.outputs["Vector"], radius.inputs[0])
    nt.links.new(radius.outputs["Value"], ramp.inputs["Fac"])
    nt.links.new(ramp.outputs["Color"], b.inputs["Base Color"])
    lin = lambda h: (*srgb_to_linear(hex_rgb(h)), 1)
    els = ramp.color_ramp.elements
    els[0].position, els[0].color = 0.0, lin(pupil)
    els[1].position, els[1].color = 1.0, lin(ring)
    for pos, col in ((0.4, pupil), (0.44, inner), (0.78, outer), (0.86, ring)):
        els.new(pos).color = lin(col)
    return m


# --------------------------------------------------------------------------- geometria


def link(ob, mat=None, smooth=True, subsurf=0):
    bpy.context.scene.collection.objects.link(ob)
    if mat is not None:
        ob.data.materials.clear()
        ob.data.materials.append(mat)
    if smooth and ob.type == "MESH":
        for poly in ob.data.polygons:
            poly.use_smooth = True
    if subsurf:
        mod = ob.modifiers.new("Subsurf", "SUBSURF")
        mod.levels = subsurf
        mod.render_levels = subsurf
    return ob


def mesh_from(name, verts, faces):
    me = bpy.data.meshes.new(name)
    me.from_pydata(verts, [], faces)
    me.update()
    return bpy.data.objects.new(name, me)


def empty(name, loc=(0, 0, 0)):
    ob = bpy.data.objects.new(name, None)
    ob.location = loc
    bpy.context.scene.collection.objects.link(ob)
    return ob


def parent_keep(child, parent):
    """Prende o filho ao pai sem mudar a posição no mundo (o pai só tem translação)."""
    child.parent = parent
    child.location = Vector(child.location) - Vector(parent.location)


def ellipsoid(name, loc, scale, mat, segments=32, rings=16):
    verts, faces = [], []
    for r in range(rings + 1):
        theta = math.pi * r / rings
        for s in range(segments):
            phi = 2 * math.pi * s / segments
            verts.append((math.sin(theta) * math.cos(phi), math.sin(theta) * math.sin(phi), math.cos(theta)))
    for r in range(rings):
        for s in range(segments):
            a = r * segments + s
            b = r * segments + (s + 1) % segments
            faces.append((a, b, b + segments, a + segments))
    ob = mesh_from(name, verts, faces)
    ob.location = loc
    ob.scale = scale
    return link(ob, mat)


def hemisphere(name, radius, mat, segments=40, rings=12):
    """Calota (metade de cima de uma esfera), com as faces viradas para fora: a pálpebra."""
    verts = [(0.0, 0.0, radius)]
    for r in range(1, rings + 1):
        th = (math.pi / 2) * r / rings
        for s in range(segments):
            ph = 2 * math.pi * s / segments
            verts.append((radius * math.sin(th) * math.cos(ph), radius * math.sin(th) * math.sin(ph), radius * math.cos(th)))
    faces = [(0, 1 + (s + 1) % segments, 1 + s) for s in range(segments)]
    for r in range(rings - 1):
        for s in range(segments):
            a = 1 + r * segments + s
            b = 1 + r * segments + (s + 1) % segments
            faces.append((a, b, b + segments, a + segments))
    faces = [fc if face_points_out(verts, fc) else tuple(reversed(fc)) for fc in faces]
    ob = link(mesh_from(name, verts, faces), mat)
    mod = ob.modifiers.new("Solidify", "SOLIDIFY")
    mod.thickness = 0.07
    mod.offset = 1.0
    return ob


def face_points_out(verts, fc):
    p = [Vector(verts[i]) for i in fc]
    n = (p[1] - p[0]).cross(p[2] - p[0])
    return n.dot(sum(p, Vector()) / len(p)) >= 0


def catmull(points, steps=3):
    """Suaviza um perfil [(r, z), ...] com Catmull-Rom para a túnica deformar sem quinas."""
    pts = [points[0], *points, points[-1]]
    out = []
    for i in range(1, len(pts) - 2):
        p0, p1, p2, p3 = pts[i - 1], pts[i], pts[i + 1], pts[i + 2]
        for s in range(steps):
            t = s / steps
            out.append(
                tuple(
                    0.5
                    * (
                        2 * p1[j]
                        + (-p0[j] + p2[j]) * t
                        + (2 * p0[j] - 5 * p1[j] + 4 * p2[j] - p3[j]) * t * t
                        + (-p0[j] + 3 * p1[j] - 3 * p2[j] + p3[j]) * t ** 3
                    )
                    for j in (0, 1)
                )
            )
    out.append(points[-1])
    return out


def lathe(name, profile, mat, segments=48, subsurf=1):
    """Revolve um perfil [(raio, z), ...] em torno do eixo Z."""
    verts, faces = [], []
    for r, z in profile:
        for s in range(segments):
            a = 2 * math.pi * s / segments
            verts.append((r * math.cos(a), r * math.sin(a), z))
    for i in range(len(profile) - 1):
        for s in range(segments):
            a = i * segments + s
            b = i * segments + (s + 1) % segments
            faces.append((a, b, b + segments, a + segments))
    return link(mesh_from(name, verts, faces), mat, subsurf=subsurf)


def tube(name, path, radii, mat, segments=24, subsurf=1, cap=True):
    """Tubo ao longo de um caminho de pontos, com raio por ponto (chapéu, mangas, varinha)."""
    path = [Vector(p) for p in path]
    verts, faces = [], []
    prev_side = None
    for i, (p, r) in enumerate(zip(path, radii)):
        if i == 0:
            t = (path[1] - path[0]).normalized()
        elif i == len(path) - 1:
            t = (path[-1] - path[-2]).normalized()
        else:
            t = (path[i + 1] - path[i - 1]).normalized()
        ref = Vector((0, 1, 0)) if abs(t.y) < 0.9 else Vector((1, 0, 0))
        side = (prev_side or t.cross(ref)).normalized()
        side = (side - t * side.dot(t)).normalized()
        prev_side = side
        up = t.cross(side).normalized()
        for s in range(segments):
            a = 2 * math.pi * s / segments
            verts.append(tuple(p + (side * math.cos(a) + up * math.sin(a)) * r))
    n = len(path)
    for i in range(n - 1):
        for s in range(segments):
            a = i * segments + s
            b = i * segments + (s + 1) % segments
            faces.append((a, b, b + segments, a + segments))
    if cap:
        verts.append(tuple(path[0]))
        verts.append(tuple(path[-1]))
        c0, c1 = len(verts) - 2, len(verts) - 1
        last = (n - 1) * segments
        for s in range(segments):
            faces.append((c0, (s + 1) % segments, s))
            faces.append((c1, last + s, last + (s + 1) % segments))
    return link(mesh_from(name, verts, faces), mat, subsurf=subsurf)


def torus(name, loc, major, minor, mat, scale=(1, 1, 1), rot=(0, 0, 0)):
    bpy.ops.mesh.primitive_torus_add(major_radius=major, minor_radius=minor, major_segments=48, minor_segments=16)
    ob = bpy.context.active_object
    ob.name = name
    ob.location = loc
    ob.scale = scale
    ob.rotation_euler = rot
    ob.data.materials.append(mat)
    for poly in ob.data.polygons:
        poly.use_smooth = True
    return ob


def star(name, loc, outer, inner, depth, mat, rot=(math.pi / 2, 0, 0), points=5):
    verts = []
    for k in range(points * 2):
        a = math.pi / 2 + math.pi * k / points
        r = outer if k % 2 == 0 else inner
        verts.append((r * math.cos(a), r * math.sin(a)))
    n = len(verts)
    v3 = [(x, y, depth / 2) for x, y in verts] + [(x, y, -depth / 2) for x, y in verts]
    v3 += [(0, 0, depth / 2 + depth * 0.6), (0, 0, -depth / 2 - depth * 0.6)]
    top, bot = 2 * n, 2 * n + 1
    faces = []
    for i in range(n):
        j = (i + 1) % n
        faces.append((top, i, j))
        faces.append((bot, n + j, n + i))
        faces.append((i, n + i, n + j, j))
    ob = mesh_from(name, v3, faces)
    ob.location = loc
    ob.rotation_euler = rot
    return link(ob, mat, smooth=False)


def stroke(name, pts, width, mat, origin=None):
    """Traço com volume (sobrancelha, boca, ondas). origin: centro do objeto, para escalar/girar no lugar."""
    o = Vector(origin) if origin else Vector()
    cu = bpy.data.curves.new(name, "CURVE")
    cu.dimensions = "3D"
    cu.bevel_depth = width
    cu.bevel_resolution = 4
    cu.use_fill_caps = True
    sp = cu.splines.new("BEZIER")
    sp.bezier_points.add(len(pts) - 1)
    for bp, p in zip(sp.bezier_points, pts):
        bp.co = Vector(p) - o
        bp.handle_left_type = "AUTO"
        bp.handle_right_type = "AUTO"
    ob = bpy.data.objects.new(name, cu)
    ob.location = o
    bpy.context.scene.collection.objects.link(ob)
    cu.materials.append(mat)
    return ob


def arc(cx, cz, w, h, n=7):
    """Parábola (x, z) de largura w; h > 0 arqueia para cima, h < 0 vira 'U'."""
    return [(cx - w / 2 + w * i / (n - 1), cz + h * (1 - (2 * i / (n - 1) - 1) ** 2)) for i in range(n)]


# --- superfície do rosto: traços e manchas acompanham a curvatura da cabeça


def face_y(x, z, lift=0.0):
    u = 1 - ((x - HEAD_C[0]) / HEAD_R[0]) ** 2 - ((z - HEAD_C[2]) / HEAD_R[2]) ** 2
    return HEAD_C[1] - HEAD_R[1] * math.sqrt(max(u, 0.0)) - lift


def on_face(x, z, lift=0.014):
    return (x, face_y(x, z, lift), z)


def face_normal(x, z):
    y = face_y(x, z)
    return Vector(((x - HEAD_C[0]) / HEAD_R[0] ** 2, (y - HEAD_C[1]) / HEAD_R[1] ** 2, (z - HEAD_C[2]) / HEAD_R[2] ** 2)).normalized()


def face_stroke(name, pts_xz, width, mat, lift=0.014):
    return stroke(name, [on_face(x, z, lift) for x, z in pts_xz], width, mat)


def decal(name, x, z, radii, mat, lift=0.0):
    """Mancha achatada deitada na pele (boca, bochecha): eixo Y local segue a normal do rosto."""
    ob = ellipsoid(name, on_face(x, z, lift), radii, mat)
    ob.rotation_mode = "QUATERNION"
    ob.rotation_quaternion = (-face_normal(x, z)).to_track_quat("-Y", "Z")
    return ob


# --------------------------------------------------------------------------- animação


def drive(target, path, index, expr):
    fc = target.driver_add(path, index) if index >= 0 else target.driver_add(path)
    fc.driver.type = "SCRIPTED"
    fc.driver.expression = expr
    if not fc.driver.is_simple_expression:
        raise ValueError(f"driver precisa ser expressão simples (roda sem Python): {expr}")
    return fc


def drive_scale(ob, expr_factor):
    """Escala uniforme animada: escala base de cada eixo vezes o fator."""
    for i, base in enumerate(tuple(ob.scale)):
        drive(ob, "scale", i, f"{f(base)}*({expr_factor})")


class Loop:
    """Expressões que fecham o ciclo em N quadros (o quadro N+1 é igual ao 1)."""

    def __init__(self, frames):
        self.n = frames
        self.w = 2 * math.pi / frames

    def sin(self, k=1, phase=0.0):
        return f"sin(frame*{f(self.w * k)}+{f(phase)})"

    def cos(self, k=1, phase=0.0):
        return f"cos(frame*{f(self.w * k)}+{f(phase)})"

    def saw(self, k=1, phase=0.0):
        """Rampa 0 -> 1, k vezes por ciclo."""
        return f"fmod(frame*{f(k / self.n)}+{f(phase)}, 1)"


def animate_robe(robe, loop):
    """Barra da túnica ondula (onda correndo em volta) e a cauda chicoteia: 4 shape keys movidas por seno/cosseno."""
    robe.shape_key_add(name="Basis")
    keys = {}
    for name in ("TailSin", "TailCos", "HemSin", "HemCos"):
        k = robe.shape_key_add(name=name, from_mix=False)
        k.slider_min, k.slider_max = -1.0, 1.0
        keys[name] = k
    for i, v in enumerate(robe.data.vertices):
        x, y, z = v.co
        r, th = math.hypot(x, y), math.atan2(y, x)
        d = smoothstep(-0.6, -1.22, z)  # 0 abaixo do cinto, 1 na ponta da cauda
        tail, cd = 0.16 * d * d, 2.6 * d
        hem = 0.14 * r * smoothstep(-0.5, -0.82, z)
        base = Vector(v.co)
        keys["TailSin"].data[i].co = base + Vector((tail * math.cos(cd), 0.45 * tail * math.sin(cd), 0))
        keys["TailCos"].data[i].co = base + Vector((-tail * math.sin(cd), 0.45 * tail * math.cos(cd), 0))
        for name, wave in (("HemCos", math.cos(5 * th)), ("HemSin", math.sin(5 * th))):
            dr = hem * wave
            keys[name].data[i].co = base + Vector((dr * math.cos(th), dr * math.sin(th), 0.5 * dr))
    drive(keys["TailSin"], "value", -1, loop.sin())
    drive(keys["TailCos"], "value", -1, loop.cos())
    drive(keys["HemSin"], "value", -1, loop.sin(2))
    drive(keys["HemCos"], "value", -1, loop.cos(2))


def animate_hat(hat, tip, loop):
    hat.shape_key_add(name="Basis")
    k = hat.shape_key_add(name="TipSway", from_mix=False)
    k.slider_min = -1.0
    for i, v in enumerate(hat.data.vertices):
        t = smoothstep(0.95, 1.7, v.co.z)
        k.data[i].co = Vector(v.co) + Vector((0.09 * t * t, 0.035 * t * t, 0))
    drive(k, "value", -1, loop.sin(1, 0.6))
    x, y, _ = tip.location
    drive(tip, "location", 0, f"{f(x)}+0.09*{loop.sin(1, 0.6)}")
    drive(tip, "location", 1, f"{f(y)}+0.035*{loop.sin(1, 0.6)}")


# --------------------------------------------------------------------------- personagem


RIG = {}


def build(loop):
    for ob in list(bpy.data.objects):
        bpy.data.objects.remove(ob)

    M = {
        "robe": material("Robe", "#6a2e1c", rough=0.6, sheen=0.35),
        "robe_dark": material("RobeDark", "#4a1f13", rough=0.62, sheen=0.35),
        "gold": material("Gold", "#f2b01e", rough=0.28, metal=1.0),
        "hat": material("Hat", "#5a2616", rough=0.58, sheen=0.35),
        "brim": material("Brim", "#3a1a10", rough=0.6, sheen=0.3),
        "skin": material("Skin", SKIN, rough=0.48, sss=0.25),
        "cheek": material("Cheek", "#f39a94", rough=0.55, sss=0.2),
        "hair": material("Hair", "#f3f5fa", rough=0.75, sheen=0.6),
        "white": material("EyeWhite", "#fbfbff", rough=0.12, coat=1.0, sss=0.1),
        "iris": iris_material("Iris", "#0b0a0a", "#c98b4a", "#7a4a22", "#2a160a"),
        "shine": material("Shine", "#ffffff", emission=3.0),
        "lash": material("Lash", "#2a1810", rough=0.6),
        "line": material("Brow", "#5a3424", rough=0.7),
        "mouth": material("Mouth", "#6b1420", rough=0.55),
        "tongue": material("Tongue", "#f07aa8", rough=0.4, sss=0.2),
        "teeth": material("Teeth", "#fdfdfd", rough=0.25, coat=0.5),
        "wood": material("Wood", "#4a2512", rough=0.55),
        "orb": material("Orb", "#ff3b4a", rough=0.25, emission=3.0),
        "glow": material("Glow", "#ffe14d", rough=0.3, emission=2.5),
        "spark": material("Spark", "#a5f3fc", rough=0.3, emission=2.0),
        "tear": material("Tear", "#7cc4ff", rough=0.05, coat=1.0, emission=0.4),
        "red": material("Red", "#e5383b", rough=0.4, sss=0.2),
        "steam": material("Steam", "#e8edf5", rough=0.9, sheen=0.5),
        "bolt": material("Bolt", "#facc15", rough=0.3, emission=2.2),
        "sweat": material("Sweat", "#8fdcff", rough=0.05, coat=1.0, emission=0.3),
        "thermo": material("Thermo", "#f1f5f9", rough=0.2, coat=1.0),
    }

    # Túnica em gota, terminando numa cauda (ele flutua, sem pernas); a parte de baixo é animada.
    profile = catmull(
        [
            (0.0, 0.08),
            (0.28, 0.08),
            (0.4, -0.05),
            (0.56, -0.32),
            (0.63, -0.55),
            (0.61, -0.72),
            (0.52, -0.86),
            (0.38, -0.98),
            (0.22, -1.08),
            (0.09, -1.16),
            (0.0, -1.21),
        ]
    )
    robe = lathe("Robe", profile, M["robe"])
    animate_robe(robe, loop)
    torus("Collar", (0, 0, 0.05), 0.29, 0.085, M["gold"])
    torus("Belt", (0, 0, -0.45), 0.6, 0.05, M["gold"])
    star("Buckle", (0, -0.64, -0.45), 0.13, 0.06, 0.05, M["gold"])

    # Mangas e mãos. O braço esquerdo gira no ombro (rotinas); a mão esquerda boia de leve.
    arm = empty("ArmPivotL", SHOULDER_L)
    arm.rotation_mode = "QUATERNION"
    sleeve_l = tube("SleeveL", [tuple(SHOULDER_L), (-0.55, -0.05, -0.25), (-0.72, -0.1, -0.38)], [0.13, 0.15, 0.19], M["robe_dark"])
    tube("SleeveR", [(0.3, 0, -0.08), (0.55, -0.05, -0.25), (0.72, -0.1, -0.38)], [0.13, 0.15, 0.19], M["robe_dark"])
    cuff_l = torus("CuffL", (-0.72, -0.1, -0.38), 0.17, 0.035, M["gold"], rot=(0, math.radians(-50), 0))
    torus("CuffR", (0.72, -0.1, -0.38), 0.17, 0.035, M["gold"], rot=(0, math.radians(50), 0))
    hand_l = ellipsoid("HandL", tuple(HAND_L), (0.12, 0.12, 0.12), M["skin"])
    for ob in (sleeve_l, cuff_l, hand_l):
        parent_keep(ob, arm)
    drive(hand_l, "location", 2, f"{f(hand_l.location.z)}+0.015*{loop.sin(1, 2.0)}")
    ellipsoid("HandR", (0.8, -0.14, -0.45), (0.12, 0.12, 0.12), M["skin"])

    # Varinha gira de leve em torno da mão; a estrela pulsa e gira.
    pivot = empty("WandPivot", (0.8, -0.14, -0.45))
    drive(pivot, "rotation_euler", 1, f"0.08*{loop.sin(1, 1.0)}")
    wand = tube("Wand", [(0.82, -0.25, -0.95), (0.95, -0.27, -0.15), (1.06, -0.29, 0.55)], [0.04, 0.04, 0.035], M["wood"], segments=12, subsurf=0)
    wand_star = ellipsoid("WandStar", (1.07, -0.3, 0.66), (0.12, 0.12, 0.12), M["orb"])
    for ob in (wand, wand_star):
        parent_keep(ob, pivot)
    drive(wand_star, "rotation_euler", 1, f"frame*{f(2 * math.pi / 5 / loop.n)}")
    drive_scale(wand_star, f"1+0.12*{loop.sin(2)}")

    # Cabeça, bochechas, nariz e tufos de cabelo branco.
    ellipsoid("Head", HEAD_C, HEAD_R, M["skin"], segments=48, rings=24)
    for side in (-1, 1):
        decal(f"Cheek{side}", side * 0.36, 0.4, (0.085, 0.012, 0.055), M["cheek"], lift=-0.004)
    ellipsoid("Nose", (0, face_y(0, NOSE_Z) + 0.025, NOSE_Z), (0.07, 0.06, 0.065), M["skin"])
    # Chapéu pontudo com a ponta caída para a direita, balançando.
    hat_path, hat_r = [], []
    for i in range(14):
        t = i / 13
        hat_path.append((0.3 * t ** 2.2, 0.28 * t, 0.9 + 0.55 * t - 0.2 * t ** 3))
        hat_r.append(0.5 * (1 - t) ** 0.85 + 0.015)
    hat = tube("Hat", hat_path, hat_r, M["hat"], segments=32)
    torus("Brim", (0, 0.06, 0.9), 0.6, 0.12, M["brim"], scale=(1, 1, 0.9))
    tip = ellipsoid("HatTip", hat_path[-1], (0.05, 0.05, 0.05), M["hat"])
    animate_hat(hat, tip, loop)

    RIG["arm"] = arm
    RIG["hand"] = hand_l
    RIG["hand_z"] = hand_l.location.z
    RIG["hand_drivers"] = list(hand_l.animation_data.drivers)

    # Brilhos girando sob a cauda.
    for i, (x, z, r) in enumerate([(-0.25, -1.12, 0.05), (0.22, -1.22, 0.04), (0.05, -1.34, 0.035)]):
        s = star(f"Spark{i}", (x, -0.3, z), r * 2, r, 0.03, M["spark"])
        ph = i * 2.1
        drive(s, "location", 0, f"{f(x)}+0.05*{loop.sin(1, ph)}")
        drive(s, "location", 2, f"{f(z)}+0.04*{loop.cos(1, ph)}")
        drive(s, "rotation_euler", 1, f"frame*{f(2 * math.pi / 5 * 2 / loop.n)}")

    return M


def build_eyes(M):
    """Globo ocular de verdade: íris com degradê, brilho e pálpebra que gira por cima do olho para piscar."""
    eyes = []
    for side in (-1, 1):
        x = side * EYE_X
        rig = empty(f"EyeRig{side}", (x, face_y(x, EYE_Z) + 0.03, EYE_Z))
        rig.scale = EYE_R
        parts = {"rig": rig, "side": side}
        parts["ball"] = ellipsoid(f"EyeBall{side}", (0, 0, 0), (1, 1, 1), M["white"])
        parts["iris"] = ellipsoid(f"Iris{side}", (0, 0, 0), (0.5, 0.2, 0.5), M["iris"])
        parts["shine"] = ellipsoid(f"Shine{side}", Vector((0.34, -0.86, 0.38)).normalized(), (0.1, 0.06, 0.1), M["shine"])
        parts["shine2"] = ellipsoid(f"ShineB{side}", Vector((-0.22, -0.93, -0.26)).normalized(), (0.05, 0.04, 0.05), M["shine"])
        lid = hemisphere(f"Lid{side}", 1.12, M["skin"])
        lash = torus(f"Lash{side}", (0, 0, 0), 1.16, 0.06, M["lash"])
        for key in ("ball", "iris", "shine", "shine2"):
            parts[key].parent = rig
        lid.parent = rig
        lash.parent = lid
        parts["lid"], parts["lash"] = lid, lash
        eyes.append(parts)
    return eyes


def aim_eyes(eyes, dx, dz, scale):
    """Gira a íris pela superfície do globo e encaixa a borda dela um pouco para dentro do branco."""
    for eye in eyes:
        lx, lz = dx / EYE_R[0], dz / EYE_R[2]
        d = Vector((lx, -math.sqrt(max(0.05, 1 - lx * lx - lz * lz)), lz)).normalized()
        rim = 0.5 * scale
        center = math.sqrt(max(0.0, 1 - rim * rim)) - 0.01
        iris = eye["iris"]
        iris.rotation_mode = "QUATERNION"
        iris.rotation_quaternion = d.to_track_quat("-Y", "Z")
        iris.location = d * center
        iris.scale = (rim, 1.06 - center, rim)


def key_blink(eyes, mood, loop):
    rest, tilt = LIDS[mood]
    b0 = round(loop.n * 0.62)
    frames = [(1, rest), (b0, rest), (b0 + 2, LID_CLOSED), (b0 + 3, LID_CLOSED), (b0 + 6, rest), (loop.n + 1, rest)]
    for eye in eyes:
        lid = eye["lid"]
        lid.animation_data_clear()
        lid.rotation_euler = (math.radians(rest), math.radians(tilt * eye["side"]), 0)
        for frame, angle in frames:
            lid.rotation_euler[0] = math.radians(angle)
            lid.keyframe_insert("rotation_euler", index=0, frame=frame)


def eye_objects(eyes):
    return [eye[k] for eye in eyes for k in ("ball", "iris", "shine", "shine2", "lid", "lash")]


def brows(prefix, M, inner_dz=0.0, outer_dz=0.0, z=0.84, lift_right=0.0):
    obs = []
    for side in (-1, 1):
        lift = lift_right if side > 0 else 0.0
        pts = [
            (side * 0.1, z + inner_dz),
            (side * 0.22, z + 0.03 + (inner_dz + outer_dz) / 2 + lift),
            (side * 0.34, z + outer_dz + lift),
        ]
        obs.append(face_stroke(f"{prefix}Brow{side}", pts, 0.024, M["line"]))
    return obs


def build_expressions(M, loop):
    """Peças de cada humor (sobrancelhas, boca, efeitos), já com as animações próprias do humor."""
    E = {mood: [] for mood in MOODS}

    def lips(name, pts, w=0.022):
        return face_stroke(name, pts, w, M["mouth"])

    E["idle"] += brows("idle", M)
    E["idle"].append(lips("idleMouth", arc(0, MOUTH_Z + 0.01, 0.2, -0.04)))

    E["listening"] += brows("listen", M, z=0.87)
    E["listening"].append(decal("listenMouth", 0, MOUTH_Z, (0.045, 0.012, 0.05), M["mouth"]))
    for i, r in enumerate((0.1, 0.17, 0.24)):
        x0 = -0.72 - i * 0.13
        pts = [(x0 - r * 0.45 * (1 - (2 * t - 1) ** 2), -0.4, 0.6 - r + 2 * r * t) for t in (0, 0.25, 0.5, 0.75, 1)]
        wave = stroke(f"listenWave{i}", pts, 0.018, M["spark"], origin=(x0, -0.4, 0.6))
        drive_scale(wave, f"1+0.18*{loop.sin(2, -i * 1.1)}")
        E["listening"].append(wave)

    E["thinking"] += brows("think", M, lift_right=0.07)
    E["thinking"].append(lips("thinkMouth", [(-0.02, MOUTH_Z + 0.01), (0.08, MOUTH_Z), (0.15, MOUTH_Z + 0.02)], 0.02))
    for i, (x, z, r) in enumerate([(-0.72, 0.95, 0.045), (-0.9, 1.1, 0.065), (-1.12, 1.3, 0.1)]):
        bubble = ellipsoid(f"thinkBubble{i}", (x, -0.4, z), (r, r * 0.8, r), M["hair"])
        drive(bubble, "location", 2, f"{f(z)}+0.025*{loop.sin(1, i * 1.3)}")
        drive_scale(bubble, f"1+0.1*{loop.sin(2, i * 1.3)}")
        E["thinking"].append(bubble)

    # speaking: boca abre e fecha num ritmo irregular (duas frequências que fecham no loop).
    E["speaking"] += brows("speak", M, z=0.86)
    talk = f"(0.3+0.7*abs(sin(frame*{f(math.pi * 6 / loop.n)}))*(0.55+0.45*abs(sin(frame*{f(math.pi * 2 / loop.n)}))))"
    mouth = decal("speakMouth", 0, MOUTH_Z, (0.11, 0.014, 0.085), M["mouth"])
    drive(mouth, "scale", 2, f"0.085*{talk}")
    tongue = decal("speakTongue", 0, MOUTH_Z - 0.045, (0.06, 0.012, 0.03), M["tongue"], lift=0.006)
    drive(tongue, "location", 2, f"{f(MOUTH_Z)}-0.045*{talk}")
    E["speaking"] += [mouth, tongue]

    # smile: olhos abertos e alegres (piscam), sorrisão aberto com dentes e língua, estrelinhas girando.
    E["smile"] += brows("smile", M, z=0.87)
    E["smile"].append(decal("smileMouth", 0, MOUTH_Z - 0.01, (0.15, 0.016, 0.09), M["mouth"]))
    E["smile"].append(decal("smileTongue", 0, MOUTH_Z - 0.055, (0.08, 0.012, 0.035), M["tongue"], lift=0.007))
    E["smile"].append(decal("smileTeeth", 0, MOUTH_Z + 0.05, (0.1, 0.012, 0.025), M["teeth"], lift=0.007))
    for i, (x, z) in enumerate([(-0.8, 1.05), (0.74, 0.72)]):
        spark = star(f"smileSpark{i}", (x, -0.4, z), 0.09, 0.035, 0.03, M["glow"])
        drive(spark, "rotation_euler", 1, f"frame*{f(2 * math.pi / 5 * 2 / loop.n)}")
        drive_scale(spark, f"1+0.25*{loop.sin(2, i * 2.0)}")
        E["smile"].append(spark)

    # cry: sobrancelhas tristes, boca para baixo, lágrimas escorrendo pelo rosto.
    E["cry"] += brows("cry", M, inner_dz=0.07, outer_dz=-0.05)
    E["cry"].append(lips("cryMouth", arc(0, MOUTH_Z - 0.01, 0.2, 0.06)))
    for side in (-1, 1):
        x = side * (EYE_X + 0.02)
        tear = ellipsoid(f"cryTear{side}", on_face(x, 0.42, 0.01), (0.035, 0.03, 0.055), M["tear"])
        drop = loop.saw(2, 0.25 if side > 0 else 0.0)
        zexpr = f"(0.44-0.3*{drop})"
        drive(tear, "location", 2, zexpr)
        # y acompanha a superfície da cabeça enquanto a lágrima desce.
        drive(
            tear,
            "location",
            1,
            f"-{f(HEAD_R[1])}*sqrt(max(0, 1-{f((x / HEAD_R[0]) ** 2)}-pow(({zexpr}-{f(HEAD_C[2])})/{f(HEAD_R[2])}, 2)))-0.015",
        )
        drive_scale(tear, f"0.6+0.6*min(1, 4*{drop})")
        E["cry"].append(tear)

    # angry: sobrancelhas em V, vapor subindo dos lados da cabeça.
    E["angry"] += brows("angry", M, inner_dz=-0.08, outer_dz=0.04, z=0.83)
    E["angry"].append(lips("angryMouth", arc(0, MOUTH_Z - 0.01, 0.22, 0.05), 0.025))
    for side in (-1, 1):
        for j in range(3):
            puff = ellipsoid(f"angrySteam{side}{j}", (side * 0.74, -0.25, 1.0), (0.08, 0.08, 0.08), M["steam"])
            rise = loop.saw(2, j / 3 + (0.5 if side > 0 else 0.0))
            drive(puff, "location", 2, f"0.95+0.35*{rise}")
            drive(puff, "location", 0, f"{f(side * 0.72)}+{f(side * 0.18)}*{rise}")
            drive_scale(puff, f"0.5+0.7*sin(3.14159*{rise})")
            E["angry"].append(puff)

    # nauseous: rosto esverdeado (tingido), boca ondulada, gota de suor descendo.
    wavy = [(-0.13, MOUTH_Z), (-0.065, MOUTH_Z + 0.035), (0, MOUTH_Z), (0.065, MOUTH_Z - 0.03), (0.13, MOUTH_Z)]
    E["nauseous"].append(lips("nausMouth", wavy, 0.02))
    sweat = ellipsoid("nausSweat", (0.5, -0.42, 0.75), (0.04, 0.03, 0.065), M["sweat"])
    drive(sweat, "location", 2, f"0.8-0.18*{loop.saw(1)}")
    E["nauseous"].append(sweat)

    # flu: nariz vermelho pulsando, termômetro na boca.
    E["flu"] += brows("flu", M, inner_dz=0.05, outer_dz=-0.03)
    nose = ellipsoid("fluNose", (0, face_y(0, NOSE_Z) + 0.015, NOSE_Z), (0.085, 0.07, 0.075), M["red"])
    drive_scale(nose, f"1+0.06*{loop.sin(2)}")
    E["flu"].append(nose)
    E["flu"].append(
        tube("fluThermo", [on_face(0.05, 0.31, 0.0), (0.25, -0.66, 0.22), (0.42, -0.72, 0.14)], [0.022, 0.022, 0.022], M["thermo"], segments=10, subsurf=0)
    )
    E["flu"].append(ellipsoid("fluBulb", (0.43, -0.72, 0.135), (0.035, 0.035, 0.035), M["red"]))
    E["flu"].append(lips("fluMouth", arc(0, MOUTH_Z, 0.12, 0.02), 0.02))

    # migraine: olhos espremidos > <, careta com dentes, raios piscando em volta da cabeça.
    for side in (-1, 1):
        x = side * EYE_X
        pts = [(x - side * 0.09, EYE_Z + 0.07), (x + side * 0.07, EYE_Z), (x - side * 0.09, EYE_Z - 0.07)]
        E["migraine"].append(face_stroke(f"migEye{side}", pts, 0.03, M["lash"], lift=0.02))
    E["migraine"] += brows("mig", M, inner_dz=-0.06, outer_dz=0.02)
    E["migraine"].append(decal("migMouth", 0, MOUTH_Z, (0.13, 0.014, 0.05), M["mouth"]))
    E["migraine"].append(decal("migTeeth", 0, MOUTH_Z, (0.11, 0.012, 0.03), M["teeth"], lift=0.006))
    for side in (-1, 1):
        x = side * 0.82
        pts = [(x, -0.4, 1.05), (x + side * 0.08, -0.4, 0.92), (x - side * 0.02, -0.4, 0.88), (x + side * 0.07, -0.4, 0.72)]
        bolt = stroke(f"migBolt{side}", pts, 0.03, M["bolt"], origin=(x + side * 0.03, -0.4, 0.88))
        drive_scale(bolt, f"0.8+0.35*abs({loop.sin(3, 0.0 if side > 0 else 1.3)})")
        E["migraine"].append(bolt)

    for obs in E.values():
        for ob in obs:
            ob.hide_render = ob.hide_viewport = True
    return E


# --------------------------------------------------------------------------- rotinas do dia


def lerp(a, b, t):
    return a + (b - a) * t


def curve(frame, points):
    """Valor no quadro, suavizado (smoothstep) entre os pontos (quadro, valor); fora deles, o extremo."""
    if frame <= points[0][0]:
        return points[0][1]
    for (f0, v0), (f1, v1) in zip(points, points[1:]):
        if frame <= f1:
            return lerp(v0, v1, smoothstep(f0, f1, frame))
    return points[-1][1]


def key(ob, frame, **props):
    for prop, value in props.items():
        setattr(ob, prop, value)
        ob.keyframe_insert(prop, frame=frame)


def arm_pose(target):
    """(posição do ombro, rotação) que leva a mão a target; se o braço não alcança, o ombro avança um pouco."""
    v = Vector(target) - SHOULDER_L
    pivot = SHOULDER_L + v * max(0.0, 1 - ARM_LEN / v.length)
    return pivot, (HAND_L - SHOULDER_L).rotation_difference(Vector(target) - pivot)


def hand_at(pivot, q):
    return pivot + q @ (HAND_L - SHOULDER_L)


def mouth_point(depth=0.02):
    return Vector((0.0, face_y(0, MOUTH_Z) - depth, MOUTH_Z))


def tilt_x(deg):
    return Quaternion((1, 0, 0), math.radians(deg))


def group(name, parts, loc=(0, 0, 0), rot=None):
    """Empty com as peças (modeladas em volta da origem) penduradas nele."""
    root = empty(name, loc)
    root.rotation_mode = "QUATERNION"
    if rot is not None:
        root.rotation_quaternion = rot
    for part in parts:
        part.parent = root
    return root


def steam(prefix, M, loop, base_z, spread=0.05, height=0.14):
    wisps = []
    for i in range(3):
        x = (i - 1) * spread
        pts = [(x, 0, 0), (x + 0.02, 0, 0.04), (x - 0.015, 0, 0.08), (x + 0.01, 0, 0.12)]
        w = stroke(f"{prefix}Steam{i}", pts, 0.008, M["steam"], origin=(x, 0, 0.06))
        rise = loop.saw(2, i / 3)
        drive(w, "location", 2, f"{f(base_z)}+{f(height)}*{rise}")
        drive_scale(w, f"0.15+0.85*sin(3.14159*{rise})")
        wisps.append(w)
    return wisps


def floating(root, loop, phase=0.0, amp=0.012):
    """Prato/tigela flutuando (é um mago): sobe e desce de leve."""
    drive(root, "location", 2, f"{f(root.location.z)}+{f(amp)}*{loop.sin(1, phase)}")


def build_props(M, loop):
    """Objetos das rotinas: xícara de café, copo d'água, prato com garfo (almoço), sopa com colher e vela (jantar)."""
    P = {}
    mug = material("Mug", "#e9533f", rough=0.3, coat=0.6)
    ceramic = material("Ceramic", "#f4f1ea", rough=0.25, coat=0.5)
    silver = material("Silver", "#d7dbe2", rough=0.22, metal=1.0)
    glass = material("Glass", "#dff3ff", rough=0.04, coat=1.0)
    principled(glass).inputs["Alpha"].default_value = 0.28
    water = material("Water", "#5ec8ff", rough=0.05, coat=1.0, emission=0.15)
    principled(water).inputs["Alpha"].default_value = 0.65
    for m in (glass, water):
        if hasattr(m, "surface_render_method"):
            m.surface_render_method = "BLENDED"
        m.use_backface_culling = False

    # Café: caneca com alça, café e fumacinha.
    cup_parts = [
        lathe("MugBody", [(0, -0.11), (0.085, -0.11), (0.088, 0.11), (0.074, 0.11), (0.071, -0.085), (0, -0.085)], mug),
        ellipsoid("MugCoffee", (0, 0, 0.07), (0.072, 0.072, 0.008), material("Coffee", "#3b2416", rough=0.15, coat=1.0)),
        torus("MugHandle", (-0.11, 0, 0.0), 0.05, 0.016, mug, rot=(math.radians(90), 0, 0)),
        star("MugStar", (0, -0.089, 0.0), 0.035, 0.015, 0.01, M["gold"]),
    ]
    cup = group("Cup", cup_parts)
    for w in steam("cup", M, loop, 0.13):
        w.parent = cup
    P["coffee"] = [cup, *cup_parts, *cup.children]

    # Água: copo transparente com água.
    glass_parts = [
        lathe("GlassBody", [(0, -0.12), (0.072, -0.12), (0.09, 0.12), (0.083, 0.12), (0.066, -0.105), (0, -0.105)], glass),
        lathe("GlassWater", [(0, -0.104), (0.065, -0.104), (0.079, 0.05), (0, 0.05)], water),
    ]
    cup_w = group("WaterGlass", glass_parts)
    P["water"] = [cup_w, *glass_parts]

    # Almoço: prato flutuante com arroz, feijão e salada; garfo com uma garfada.
    plate_parts = [
        lathe("Plate", [(0, 0), (0.15, 0), (0.22, 0.035), (0.212, 0.042), (0.145, 0.012), (0, 0.012)], ceramic),
        ellipsoid("Rice", (-0.05, 0.03, 0.035), (0.075, 0.065, 0.035), material("RiceMat", "#fbf7ec", rough=0.7)),
        ellipsoid("Salad", (0.03, -0.08, 0.03), (0.06, 0.04, 0.016), material("SaladMat", "#5fb84a", rough=0.6, sss=0.2)),
        ellipsoid("Tomato", (0.1, -0.035, 0.032), (0.035, 0.035, 0.02), material("TomatoMat", "#e8402f", rough=0.3, coat=0.5)),
    ]
    beans = material("BeansMat", "#5a2f1c", rough=0.4, coat=0.4)
    for i, (x, y) in enumerate([(0.06, 0.05), (0.09, 0.07), (0.05, 0.08), (0.08, 0.035), (0.11, 0.05)]):
        plate_parts.append(ellipsoid(f"Bean{i}", (x, y, 0.028), (0.016, 0.011, 0.01), beans))
    plate = group("PlateRig", plate_parts, (-0.2, -0.84, -0.5), tilt_x(20))
    floating(plate, loop)
    fork_parts = [
        tube("ForkHandle", [(0, 0, -0.05), (0, 0, 0.1), (0, 0, 0.22)], [0.013, 0.012, 0.009], silver, segments=12, subsurf=0),
        ellipsoid("ForkNeck", (0, 0, 0.225), (0.026, 0.008, 0.012), silver),
    ]
    for i, x in enumerate((-0.016, 0.0, 0.016)):
        fork_parts.append(tube(f"ForkTine{i}", [(x, 0, 0.225), (x, 0, 0.3)], [0.0045, 0.0035], silver, segments=8, subsurf=0))
    fork = group("Fork", fork_parts)
    bite = ellipsoid("Bite", (0, -0.012, 0.29), (0.032, 0.026, 0.026), material("BiteMat", "#fbf7ec", rough=0.7))
    bite.parent = fork
    P["lunch"] = [plate, *plate_parts, fork, *fork_parts, bite]
    P["_lunch"] = {"plate": plate, "food": Vector((-0.05, 0.03, 0.05)), "tool": fork, "bite": bite, "len": 0.3}

    # Jantar: sopa quente com colher e uma vela acesa ao lado.
    soup = material("Soup", "#e88a2e", rough=0.2, coat=0.8, sss=0.2)
    bowl_parts = [
        lathe("Bowl", [(0, 0), (0.08, 0), (0.15, 0.1), (0.162, 0.112), (0.145, 0.112), (0.072, 0.016), (0, 0.016)], material("BowlMat", "#3f5fd8", rough=0.3, coat=0.6)),
        ellipsoid("SoupTop", (0, 0, 0.085), (0.135, 0.135, 0.01), soup),
    ]
    bowl = group("BowlRig", bowl_parts, (-0.18, -0.84, -0.52), tilt_x(16))
    floating(bowl, loop, phase=1.0)
    for w in steam("bowl", M, loop, 0.13, spread=0.06, height=0.16):
        w.parent = bowl
        P.setdefault("_bowl_steam", []).append(w)
    candle_parts = [
        lathe("Candle", [(0, 0), (0.035, 0), (0.035, 0.15), (0, 0.15)], material("Wax", "#fff4d6", rough=0.5, sss=0.4)),
        torus("CandleHolder", (0, 0, 0.005), 0.05, 0.016, M["gold"]),
        tube("Wick", [(0, 0, 0.15), (0, 0, 0.175)], [0.004, 0.003], material("WickMat", "#2b2118"), segments=6, subsurf=0),
    ]
    flame = ellipsoid("Flame", (0, 0, 0.2), (0.02, 0.02, 0.04), material("FlameMat", "#ffb347", emission=6.0))
    drive(flame, "scale", 2, f"0.04*(1+0.18*{loop.sin(6)}+0.08*{loop.sin(11, 1.3)})")
    drive(flame, "rotation_euler", 1, f"0.12*{loop.sin(5, 0.7)}")
    candle = group("CandleRig", [*candle_parts, flame], (-0.52, -0.76, -0.52))
    spoon_parts = [
        tube("SpoonHandle", [(0, 0, -0.05), (0, 0, 0.1), (0, 0, 0.2)], [0.012, 0.011, 0.008], silver, segments=12, subsurf=0),
        ellipsoid("SpoonBowl", (0, 0, 0.25), (0.034, 0.014, 0.05), silver),
    ]
    spoon = group("Spoon", spoon_parts)
    sip = ellipsoid("SpoonSoup", (0, -0.011, 0.25), (0.027, 0.006, 0.038), soup)
    sip.parent = spoon
    P["dinner"] = [bowl, *bowl_parts, *P["_bowl_steam"], candle, *candle_parts, flame, spoon, *spoon_parts, sip]
    P["_dinner"] = {"plate": bowl, "food": Vector((0.0, 0.0, 0.1)), "tool": spoon, "bite": sip, "len": 0.27}

    build_working_props(M, loop, P)

    # Brilhos de levitação sob o prato e a tigela.
    for name, root in (("lunch", plate), ("dinner", bowl)):
        for i, x in enumerate((-0.14, 0.12)):
            st = star(f"{name}Lev{i}", (x, 0, -0.07), 0.03, 0.012, 0.01, M["spark"])
            st.parent = root
            drive(st, "rotation_euler", 1, f"frame*{f(2 * math.pi / 5 * 2 / loop.n)}")
            P[name].append(st)

    for name in ACTIVITIES:
        for ob in P[name]:
            ob.hide_render = ob.hide_viewport = True
    return P


def box(name, loc, size, mat, left=False, bevel=0.0):
    """Caixa de tamanho `size`, centrada em `loc` (ou com a face da esquerda em `loc`, para barras que crescem em x)."""
    x0, x1 = (0.0, 1.0) if left else (-0.5, 0.5)
    verts = [(x0, -0.5, -0.5), (x1, -0.5, -0.5), (x1, 0.5, -0.5), (x0, 0.5, -0.5),
             (x0, -0.5, 0.5), (x1, -0.5, 0.5), (x1, 0.5, 0.5), (x0, 0.5, 0.5)]
    faces = [(0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)]
    ob = mesh_from(name, verts, faces)
    ob.location = loc
    ob.scale = size
    link(ob, mat, smooth=False)
    if bevel:
        mod = ob.modifiers.new("Bevel", "BEVEL")
        mod.width = bevel
        mod.segments = 2
    return ob


# Teclado flutuante na frente do personagem e o ponto (no teclado) em que a mão esquerda digita.
KEYBOARD_AT = (0.02, -0.95, -0.6)
KEYBOARD_TILT = 38.0
KEYBOARD_SCALE = 1.9
TYPE_CENTER = Vector((-0.13, 0.0, 0.05))


def build_working_props(M, loop, P):
    """Trabalhando: teclado flutuante (a mão digita) e um painel holográfico com barras de progresso e engrenagens."""
    holo = material("Holo", "#12204a", rough=0.3, emission=0.25)
    principled(holo).inputs["Alpha"].default_value = 0.6
    if hasattr(holo, "surface_render_method"):
        holo.surface_render_method = "BLENDED"
    holo.use_backface_culling = False
    kb_base = material("KeyboardBase", "#6b7690", rough=0.45, metal=0.3)
    kb_key = material("KeyboardKey", "#ffffff", rough=0.4)

    parts = [box("KbBase", (0, 0, 0), (0.34, 0.15, 0.03), kb_base, bevel=0.008)]
    for row in range(3):
        for col in range(7):
            x = -0.135 + col * 0.045
            y = -0.045 + row * 0.045
            parts.append(box(f"Key{row}{col}", (x, y, 0.0245), (0.036, 0.036, 0.018), kb_key, bevel=0.004))
    kb = group("Keyboard", parts, KEYBOARD_AT, tilt_x(KEYBOARD_TILT))
    kb.scale = (KEYBOARD_SCALE,) * 3
    floating(kb, loop, phase=0.5)
    # Brilhos de levitação sob o teclado.
    for i, x in enumerate((-0.13, 0.13)):
        st = star(f"workLev{i}", (x, 0, -0.07), 0.03, 0.012, 0.01, M["spark"])
        st.parent = kb
        drive(st, "rotation_euler", 1, f"frame*{f(2 * math.pi / 5 * 2 / loop.n)}")
        parts.append(st)

    # Painel holográfico ao lado da cabeça: moldura, barras que enchem e esvaziam, engrenagens girando.
    panel_parts = [box("HoloPanel", (0, 0, 0), (0.62, 0.02, 0.46), holo, bevel=0.01)]
    for i, (z, w, ph) in enumerate(((0.12, 0.34, 0.0), (0.0, 0.34, 2.1), (-0.12, 0.34, 4.2))):
        bar = box(f"HoloBar{i}", (-0.27, -0.02, z), (w, 0.012, 0.045), M["spark"], left=True)
        drive(bar, "scale", 0, f"{f(w)}*(0.55+0.4*{loop.sin(1, ph)})")
        panel_parts.append(bar)
    gear_big = star("HoloGear", (0.17, -0.025, 0.1), 0.095, 0.072, 0.02, M["glow"], points=8)
    gear_small = star("HoloGearS", (0.06, -0.025, 0.2), 0.055, 0.04, 0.02, M["glow"], points=6)
    drive(gear_big, "rotation_euler", 1, f"frame*{f(2 * math.pi / loop.n)}")
    drive(gear_small, "rotation_euler", 1, f"-frame*{f(2 * math.pi / loop.n * 1.5)}")
    panel_parts += [gear_big, gear_small]
    panel = group("HoloRig", panel_parts, (-1.05, -0.45, 0.78), Quaternion((0, 0, 1), -0.25))
    floating(panel, loop, phase=2.0, amp=0.02)
    P["working"] = [kb, *parts, panel, *panel_parts]
    for ob in P["working"]:
        ob.hide_render = ob.hide_viewport = True


def build_activity_faces(M):
    """Sobrancelhas e boca de cada rotina (a boca de comer abre e mastiga)."""
    F = {}
    for name in ACTIVITIES:
        F[name] = brows(f"{name}Brow", M, inner_dz=-0.035) if name == "working" else brows(f"{name}Brow", M)
    F["coffee"].append(face_stroke("coffeeMouth", arc(0, MOUTH_Z + 0.01, 0.16, -0.035), 0.02, M["mouth"]))
    F["water"].append(face_stroke("waterMouth", arc(0, MOUTH_Z + 0.01, 0.16, -0.035), 0.02, M["mouth"]))
    F["working"].append(face_stroke("workMouth", arc(0, MOUTH_Z + 0.01, 0.12, -0.015), 0.02, M["mouth"]))
    for name in ("lunch", "dinner"):
        mouth = decal(f"{name}Mouth", 0, MOUTH_Z, (0.075, 0.014, 0.015), M["mouth"])
        F[name].append(mouth)
        F[f"_{name}_mouth"] = mouth
    for name in ACTIVITIES:
        for ob in F[name]:
            ob.hide_render = ob.hide_viewport = True
    return F


def bake_face(eyes, frame, lid_deg, look):
    """Pálpebras e olhar do quadro (rotinas): pisca e olha para a comida."""
    aim_eyes(eyes, *look)
    for eye in eyes:
        iris = eye["iris"]
        for prop in ("location", "rotation_quaternion", "scale"):
            iris.keyframe_insert(prop, frame=frame)
        key(eye["lid"], frame, rotation_euler=(math.radians(lid_deg), 0.0, 0.0))


def bake_arm(arm, frame, pose_a, pose_b, t):
    pivot = pose_a[0].lerp(pose_b[0], t)
    q = pose_a[1].slerp(pose_b[1], t)
    key(arm, frame, location=pivot, rotation_quaternion=q)
    return hand_at(pivot, q)


def bake_drink(name, rig, eyes, P, loop):
    """Leva a bebida à boca: segura no peito, ergue, toma um gole (inclinando), abaixa; pisca no fim."""
    cup = P[name][0]
    if name == "coffee":
        rim, grip, tilt, hold = Vector((0, 0.085, 0.11)), Vector((-0.145, 0, 0)), -38.0, Vector((-0.5, -0.64, -0.25))
        sip_eyes = LID_CLOSED  # saboreando o café
        sip_look = (0.0, 0.0, 1.0)
    else:
        rim, grip, tilt, hold = Vector((0, 0.09, 0.12)), Vector((-0.11, 0, 0)), -52.0, Vector((-0.5, -0.64, -0.25))
        sip_eyes = -40.0
        sip_look = (0.0, 0.03, 1.0)
    center_up = mouth_point(0.012) - tilt_x(tilt) @ rim
    pose_hold = arm_pose(hold)
    pose_up = arm_pose(center_up + tilt_x(tilt) @ grip)
    lift = [(1, 0.0), (8, 0.0), (18, 1.0), (28, 1.0), (38, 0.0), (49, 0.0)]
    angle = [(1, 0.0), (14, 0.0), (20, tilt), (27, tilt), (32, 0.0), (49, 0.0)]
    lids = [(1, LID_REST), (17, LID_REST), (20, sip_eyes), (27, sip_eyes), (30, LID_REST),
            (42, LID_REST), (43, LID_CLOSED), (45, LID_CLOSED), (47, LID_REST)]
    for fr in range(1, loop.n + 1):
        t = curve(fr, lift)
        hand = bake_arm(rig["arm"], fr, pose_hold, pose_up, t)
        rot = tilt_x(curve(fr, angle))
        key(cup, fr, location=hand - rot @ grip, rotation_quaternion=rot)
        look_cup = (-0.022, -0.035, 1.0)
        look = tuple(lerp(a, b, t) for a, b in zip(look_cup, sip_look))
        bake_face(eyes, fr, curve(fr, lids), look)


def bake_meal(name, rig, eyes, P, F, loop):
    """Pega comida no prato, leva à boca (abre), mastiga enquanto volta ao prato; pisca no fim."""
    cfg = P[f"_{name}"]
    tool, bite, length = cfg["tool"], cfg["bite"], cfg["len"]
    bpy.context.view_layer.update()
    food = cfg["plate"].matrix_world @ cfg["food"]
    mouth = mouth_point(0.03)
    dir_plate = Vector((0.31, -0.15, -0.93)).normalized()
    dir_mouth = Vector((0.6, 0.44, 0.67)).normalized()
    pose_plate = arm_pose(food - dir_plate * length)
    pose_mouth = arm_pose(mouth - dir_mouth * length)
    q_plate = dir_plate.to_track_quat("Z", "Y")
    q_mouth = dir_mouth.to_track_quat("Z", "Y")
    lift = [(1, 0.0), (6, 0.0), (16, 1.0), (20, 1.0), (30, 0.0), (49, 0.0)]
    bite_scale = [(1, 0.0), (3, 0.0), (5, 1.0), (18, 1.0), (20, 0.0), (49, 0.0)]
    yum = LID_CLOSED if name == "dinner" else LID_REST
    lids = [(1, LID_REST), (16, LID_REST), (18, yum), (22, yum), (24, LID_REST),
            (42, LID_REST), (43, LID_CLOSED), (45, LID_CLOSED), (47, LID_REST)]
    mouth_ob = F[f"_{name}_mouth"]
    base = tuple(mouth_ob.scale)
    bite_base = Vector(bite.scale)
    for fr in range(1, loop.n + 1):
        t = curve(fr, lift)
        hand = bake_arm(rig["arm"], fr, pose_plate, pose_mouth, t)
        q = q_plate.slerp(q_mouth, t)
        key(tool, fr, location=hand + q @ Vector((0, 0, 0.02)), rotation_quaternion=q)
        key(bite, fr, scale=bite_base * curve(fr, bite_scale))
        # Boca: abre para a garfada, mastiga (20-40) e fecha.
        if 13 <= fr <= 20:
            opening = smoothstep(13, 17, fr)
        elif 20 < fr <= 40:
            opening = 0.35 + 0.35 * abs(math.sin((fr - 20) * math.pi / 5))
        else:
            opening = smoothstep(46, 40, fr) * 0.35 if fr > 40 else 0.0
        key(mouth_ob, fr, scale=(base[0] * (1 - 0.25 * opening), base[1], base[2] + 0.06 * opening))
        look_plate = (-0.02, -0.045, 1.0)
        look = tuple(lerp(a, b_, t) for a, b_ in zip(look_plate, (0.0, -0.005, 1.0)))
        bake_face(eyes, fr, curve(fr, lids), look)


def bake_work(rig, eyes, P, loop):
    """Digita no teclado com a mão esquerda (toques e leve vaivém), olhando do teclado para o painel; pisca perto do fim."""
    kb = P["working"][0]
    bpy.context.view_layer.update()
    lids = [(1, LID_REST), (36, LID_REST), (37, LID_CLOSED), (39, LID_CLOSED), (41, LID_REST), (loop.n + 1, LID_REST)]
    for fr in range(1, loop.n + 1):
        ph = 2 * math.pi * (fr - 1) / loop.n
        tap = 0.5 + 0.5 * math.sin(6 * ph)
        local = TYPE_CENTER + Vector((0.07 * math.sin(2 * ph), 0.025 * math.cos(2 * ph), 0.055 * tap))
        pivot, q = arm_pose(kb.matrix_world @ local)
        key(rig["arm"], fr, location=pivot, rotation_quaternion=q)
        glance = 0.5 + 0.5 * math.sin(ph)
        look = (lerp(-0.02, -0.045, glance), lerp(-0.04, 0.03, glance), 1.0)
        bake_face(eyes, fr, curve(fr, lids), look)


def bake_activity(name, rig, eyes, P, F, loop):
    if name in ("coffee", "water"):
        bake_drink(name, rig, eyes, P, loop)
    elif name == "working":
        bake_work(rig, eyes, P, loop)
    else:
        bake_meal(name, rig, eyes, P, F, loop)


def reset_rig(rig, eyes):
    """Volta braço e olhos ao repouso dos humores (as rotinas gravam keyframes neles)."""
    rig["arm"].animation_data_clear()
    rig["arm"].location = SHOULDER_L
    rig["arm"].rotation_quaternion = (1, 0, 0, 0)
    for eye in eyes:
        eye["iris"].animation_data_clear()
    for fc in rig["hand_drivers"]:
        fc.mute = False


# --------------------------------------------------------------------------- cena e render


def setup_scene(size, loop, fps):
    scene = bpy.context.scene
    try:
        scene.render.engine = "BLENDER_EEVEE_NEXT"
    except TypeError:
        scene.render.engine = "BLENDER_EEVEE"
    ee = scene.eevee
    ee.taa_render_samples = 32
    for prop, value in (("use_raytracing", True), ("use_shadows", True), ("use_fast_gi", True), ("shadow_ray_count", 2)):
        if hasattr(ee, prop):
            setattr(ee, prop, value)
    try:
        scene.view_settings.view_transform = "AgX"
        for look in ("AgX - Punchy", "AgX - Medium High Contrast"):
            try:
                scene.view_settings.look = look
                break
            except TypeError:
                continue
    except TypeError:
        scene.view_settings.view_transform = "Standard"

    scene.render.film_transparent = True
    scene.render.resolution_x = scene.render.resolution_y = size
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGBA"
    scene.render.fps = fps
    scene.frame_start, scene.frame_end = 1, loop.n

    world = bpy.data.worlds.new("World")
    scene.world = world
    world.use_nodes = True
    bg = next(n for n in world.node_tree.nodes if n.type == "BACKGROUND")
    bg.inputs["Color"].default_value = (0.16, 0.17, 0.24, 1)
    bg.inputs["Strength"].default_value = 0.6

    # Câmera em perspectiva, um pouco de lado e de cima: é o que dá volume ao personagem.
    target = Vector((0.08, 0.0, 0.2))
    az, el, dist = math.radians(-14), math.radians(7), 9.4
    cam = bpy.data.cameras.new("Cam")
    cam.lens = 85
    cam_ob = bpy.data.objects.new("Cam", cam)
    scene.collection.objects.link(cam_ob)
    cam_ob.location = target + Vector((math.sin(az) * math.cos(el), -math.cos(az) * math.cos(el), math.sin(el))) * dist
    cam_ob.rotation_euler = (target - cam_ob.location).to_track_quat("-Z", "Y").to_euler()
    scene.camera = cam_ob

    # Luz de três pontos: principal quente, preenchimento frio e contraluz para destacar o contorno.
    for name, loc, energy, size_m, color in (
        ("Key", (-3.2, -4.6, 4.4), 900, 3.0, (1.0, 0.95, 0.88)),
        ("Fill", (4.2, -3.4, 0.8), 260, 4.0, (0.78, 0.85, 1.0)),
        ("Rim", (2.6, 3.8, 3.2), 1100, 2.0, (0.85, 0.8, 1.0)),
    ):
        light = bpy.data.lights.new(name, "AREA")
        light.energy, light.size, light.color = energy, size_m, color
        ob = bpy.data.objects.new(name, light)
        scene.collection.objects.link(ob)
        ob.location = loc
        ob.rotation_euler = (target - Vector(loc)).to_track_quat("-Z", "Y").to_euler()


def encode_webp(frames, out_path, fps, quality):
    tool = shutil.which("img2webp")
    if not tool:
        raise SystemExit("img2webp não encontrado (instale o libwebp: brew install webp / apt install webp).")
    duration = str(round(1000 / fps))
    cmd = [tool, "-loop", "0", "-lossy", "-q", str(quality), "-m", "6", "-d", duration, *frames, "-o", out_path]
    subprocess.run(cmd, check=True, stdout=subprocess.DEVNULL)


def render_loop(name, out_dir, work, args, loop):
    """Renderiza o loop do humor/rotina já montado na cena: WebP animado, ou só alguns quadros (--preview)."""
    scene = bpy.context.scene
    frames_dir = os.path.join(work, name)
    os.makedirs(frames_dir, exist_ok=True)
    if args.preview:
        for fr in [int(x) for x in args.preview.split(",") if x.strip()]:
            scene.frame_set(fr)
            scene.render.filepath = os.path.join(out_dir, f"{name}-{fr:02d}.png")
            bpy.ops.render.render(write_still=True)
        print(f"[zefiro] {name} -> prévia {args.preview}")
        return
    scene.render.filepath = os.path.join(frames_dir, "f_")
    bpy.ops.render.render(animation=True)
    frames = [os.path.join(frames_dir, f"f_{i:04d}.png") for i in range(1, loop.n + 1)]
    target = os.path.join(out_dir, f"{name}.webp")
    encode_webp(frames, target, args.fps, args.quality)
    print(f"[zefiro] {name} -> {target} ({os.path.getsize(target) // 1024} KB, {loop.n} quadros)")


def show_only(groups, current):
    for name, obs in groups.items():
        if name.startswith("_"):
            continue
        for ob in obs:
            ob.hide_render = ob.hide_viewport = name != current


def render_all(M, E, eyes, P, F, loop, args):
    out_dir = os.path.abspath(args.out)
    os.makedirs(out_dir, exist_ok=True)
    tint = {"angry": SKIN_ANGRY, "nauseous": SKIN_NAUSEOUS}
    only = {m.strip() for m in args.only.split(",") if m.strip()}
    work = args.keep_frames or tempfile.mkdtemp(prefix="zefiro-")
    for mood in MOODS:
        if only and mood not in only:
            continue
        reset_rig(RIG, eyes)
        show_only(E, mood)
        show_only(P, None)
        show_only(F, None)
        open_eyes = mood in LIDS
        for ob in eye_objects(eyes):
            ob.hide_render = ob.hide_viewport = not open_eyes
        if open_eyes:
            aim_eyes(eyes, *LOOK[mood])
            key_blink(eyes, mood, loop)
        set_color(M["skin"], tint.get(mood, SKIN))
        bpy.data.objects["Nose"].hide_render = mood == "flu"
        render_loop(mood, out_dir, work, args, loop)

    for name in ACTIVITIES:
        if only and name not in only:
            continue
        reset_rig(RIG, eyes)
        show_only(E, None)
        show_only(P, name)
        show_only(F, name)
        for ob in eye_objects(eyes):
            ob.hide_render = ob.hide_viewport = False
        for eye in eyes:
            eye["lid"].animation_data_clear()
        # A mão segura o objeto: sem a boiada da mão, que o soltaria.
        for fc in RIG["hand_drivers"]:
            fc.mute = True
        RIG["hand"].location.z = RIG["hand_z"]
        set_color(M["skin"], SKIN)
        bpy.data.objects["Nose"].hide_render = False
        bake_activity(name, RIG, eyes, P, F, loop)
        render_loop(name, out_dir, work, args, loop)
    if not args.keep_frames:
        shutil.rmtree(work, ignore_errors=True)

    # Deixa o .blend aberto no humor padrão.
    reset_rig(RIG, eyes)
    show_only(E, "idle")
    show_only(P, None)
    show_only(F, None)
    for ob in eye_objects(eyes):
        ob.hide_render = ob.hide_viewport = False
    aim_eyes(eyes, *LOOK["idle"])
    key_blink(eyes, "idle", loop)
    set_color(M["skin"], SKIN)
    bpy.data.objects["Nose"].hide_render = False


def main():
    args = parse_args()
    loop = Loop(args.frames)
    M = build(loop)
    eyes = build_eyes(M)
    E = build_expressions(M, loop)
    P = build_props(M, loop)
    F = build_activity_faces(M)
    setup_scene(args.size, loop, args.fps)
    render_all(M, E, eyes, P, F, loop, args)
    if args.blend:
        os.makedirs(os.path.dirname(os.path.abspath(args.blend)), exist_ok=True)
        bpy.ops.wm.save_as_mainfile(filepath=os.path.abspath(args.blend), compress=True)
        print(f"[zefiro] blend -> {args.blend}")


if __name__ == "__main__":
    main()
