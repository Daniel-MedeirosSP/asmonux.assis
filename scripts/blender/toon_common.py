"""Peças para personagens modelados a partir de uma imagem de referência (e não do boneco do Zéfiro).

- Sombreamento de desenho: cor chapada em 2-3 tons (cel) e contorno preto (casca invertida).
- Cabeça com queixo (afunila embaixo) e o rosto acompanhando essa forma.
- Cabelo em lâminas planas (mechas angulosas), membros com músculo (seção elíptica) e mãos com dedos.
- Braços e pernas continuam presos ao mesmo esqueleto do molde (Z.RIG), então as rotinas e as atividades de
  combate funcionam sem mudança.

Uso: configurar a cabeça com `set_head(...)`, chamar `install()` e depois `C.run(build, ...)`.
"""

import math
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__)) if "__file__" in globals() else os.path.abspath("scripts/blender")
if HERE not in sys.path:
    sys.path.insert(0, HERE)

import bmesh  # noqa: E402
import bpy  # noqa: E402
from mathutils import Vector  # noqa: E402

import build_zefiro_skin as Z  # noqa: E402

INK = "#0b0a10"
_S = {"outline": None, "jaw": 0.0}


# --------------------------------------------------------------------------- materiais de desenho


def _lin(color):
    return (*Z.srgb_to_linear(Z.hex_rgb(color)), 1.0)


def _tone(color, k):
    r, g, b, _ = _lin(color)
    return (min(1.0, r * k), min(1.0, g * k), min(1.0, b * k), 1.0)


def _paint(m, color):
    """Pinta as três faixas do degradê (sombra, tom base, luz) a partir de uma cor."""
    shade, light, light_color = m["toon_shade"], m["toon_light"], m["toon_light_color"]
    els = m.node_tree.nodes["ToonRamp"].color_ramp.elements
    els[0].color = _tone(color, shade)
    els[1].color = _lin(color)
    els[2].color = _lin(light_color) if light_color else _tone(color, light)


def toon(name, color, shade=0.6, light=1.12, light_color=None, steps=(0.3, 0.8), gain=0.6):
    """Material de desenho: sombra / tom base / luz em faixas duras. `light_color` troca o tom da luz (brilho do cabelo)."""
    m = Z.material(name, color, rough=0.6)
    nt = m.node_tree
    out = next(n for n in nt.nodes if n.type == "OUTPUT_MATERIAL")
    diffuse = nt.nodes.new("ShaderNodeBsdfDiffuse")
    diffuse.inputs["Color"].default_value = (1, 1, 1, 1)
    to_rgb = nt.nodes.new("ShaderNodeShaderToRGB")
    ramp = nt.nodes.new("ShaderNodeValToRGB")
    ramp.name = "ToonRamp"
    ramp.color_ramp.interpolation = "CONSTANT"
    els = ramp.color_ramp.elements
    els[0].position = 0.0
    els[1].position = steps[0]
    els.new(steps[1])
    emit = nt.nodes.new("ShaderNodeEmission")
    nt.links.new(diffuse.outputs["BSDF"], to_rgb.inputs["Shader"])
    bw = nt.nodes.new("ShaderNodeRGBToBW")
    mul = nt.nodes.new("ShaderNodeMath")
    mul.operation = "MULTIPLY"
    mul.inputs[1].default_value = gain
    nt.links.new(to_rgb.outputs["Color"], bw.inputs["Color"])
    nt.links.new(bw.outputs["Val"], mul.inputs[0])
    nt.links.new(mul.outputs["Value"], ramp.inputs["Fac"])
    nt.links.new(ramp.outputs["Color"], emit.inputs["Color"])
    nt.links.new(emit.outputs["Emission"], out.inputs["Surface"])
    m["toon_shade"], m["toon_light"], m["toon_light_color"] = shade, light, light_color or ""
    _paint(m, color)
    return m


def outline_material():
    if _S["outline"] is None:
        m = Z.material("Outline", INK, rough=1.0)
        m.use_backface_culling = True
        _S["outline"] = m
    return _S["outline"]


def outlined(ob, width=0.02):
    """Contorno preto de desenho: casca invertida (Solidify com normais viradas) com a largura em unidades do mundo."""
    if ob.type != "MESH":
        return ob
    ob.data.materials.append(outline_material())
    s = (abs(ob.scale[0]) + abs(ob.scale[1]) + abs(ob.scale[2])) / 3
    bm = bmesh.new()
    bm.from_mesh(ob.data)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    bm.to_mesh(ob.data)
    bm.free()
    mod = ob.modifiers.new("Outline", "SOLIDIFY")
    mod.thickness = width / max(s, 1e-3)
    mod.offset = 1.0
    mod.use_flip_normals = True
    mod.material_offset = 1
    mod.material_offset_rim = 1
    return ob


# --------------------------------------------------------------------------- formas


def loft(name, path, rx, ry, mat, wide=None, segments=20, subsurf=1, cap=True, line=0.02):
    """Sólido ao longo de um caminho com seção elíptica (rx = eixo largo, ry = eixo fino) por ponto. `wide` fixa o eixo largo."""
    path = [Vector(p) for p in path]
    n = len(path)
    verts, faces = [], []
    for i, (p, a, b) in enumerate(zip(path, rx, ry)):
        t = (path[min(i + 1, n - 1)] - path[max(i - 1, 0)]).normalized()
        w = Vector(wide) if wide is not None else Vector((0, 1, 0)).cross(t)
        w = w - t * w.dot(t)
        if w.length < 1e-4:
            w = Vector((1, 0, 0)) - t * t.x
        w.normalize()
        d = t.cross(w).normalized()
        for s in range(segments):
            ang = 2 * math.pi * s / segments
            verts.append(tuple(p + w * (math.cos(ang) * a) + d * (math.sin(ang) * b)))
    for i in range(n - 1):
        for s in range(segments):
            a = i * segments + s
            b = i * segments + (s + 1) % segments
            faces.append((a, b, b + segments, a + segments))
    if cap:
        verts += [tuple(path[0]), tuple(path[-1])]
        c0, c1 = len(verts) - 2, len(verts) - 1
        last = (n - 1) * segments
        for s in range(segments):
            faces.append((c0, (s + 1) % segments, s))
            faces.append((c1, last + s, last + (s + 1) % segments))
    ob = Z.link(Z.mesh_from(name, verts, faces), mat, subsurf=subsurf)
    return outlined(ob, line) if line else ob


def blade(name, base, tip, width, thick, mat, bend=(0, 0, 0), n=9, line=0.016):
    """Mecha plana e pontuda (cabelo de desenho), curvada pelo `bend` no meio do caminho."""
    b, t = Vector(base), Vector(tip)
    c = (b + t) / 2 + Vector(bend)
    path, rx, ry = [], [], []
    for i in range(n):
        u = i / (n - 1)
        path.append((1 - u) ** 2 * b + 2 * (1 - u) * u * c + u * u * t)
        rx.append(width * (1 - u) ** 0.85 + 0.004)
        ry.append(thick * (1 - u) ** 0.6 + 0.004)
    return loft(name, path, rx, ry, mat, segments=12, line=line)


def ball(name, loc, radii, mat, line=0.018, **kw):
    return outlined(Z.ellipsoid(name, loc, radii, mat, **kw), line) if line else Z.ellipsoid(name, loc, radii, mat, **kw)


def lathe(name, profile, mat, flat_y=0.78, line=0.02, **kw):
    """Tronco/roupa: perfil revolucionado e achatado de frente para trás (corpo não é redondo)."""
    ob = Z.lathe(name, profile, mat, **kw)
    ob.scale = (1.0, flat_y, 1.0)
    return outlined(ob, line) if line else ob


# --------------------------------------------------------------------------- cabeça e rosto


def _taper(uz):
    """Fator que afunila a cabeça embaixo (queixo): 1 no topo e no meio, (1 - jaw) na ponta de baixo."""
    t = max(0.0, (-uz - 0.05) / 0.95)
    return 1.0 - _S["jaw"] * t * t * (3 - 2 * t)


def set_head(center, radii, jaw=0.0):
    """Define o tamanho da cabeça e o afunilamento do queixo (0 = elipsoide, 0.4 = queixo marcado)."""
    Z.HEAD_C, Z.HEAD_R = center, radii
    _S["jaw"] = jaw


def _face_y(x, z, lift=0.0):
    uz = (z - Z.HEAD_C[2]) / Z.HEAD_R[2]
    k = _taper(uz)
    ux = (x - Z.HEAD_C[0]) / (Z.HEAD_R[0] * k)
    u = 1 - ux * ux - uz * uz
    return Z.HEAD_C[1] - Z.HEAD_R[1] * k * math.sqrt(max(u, 0.0)) - lift


def head(name, mat, segments=48, rings=28, line=0.02):
    """Cabeça com queixo: elipsoide cujos anéis de baixo afunilam; o rosto (olhos, boca) segue essa superfície."""
    c, r = Vector(Z.HEAD_C), Z.HEAD_R
    verts, faces = [], []
    for i in range(rings + 1):
        th = math.pi * i / rings
        uz = math.cos(th)
        k = _taper(uz)
        for s in range(segments):
            ph = 2 * math.pi * s / segments
            verts.append((c.x + r[0] * k * math.sin(th) * math.cos(ph), c.y + r[1] * k * math.sin(th) * math.sin(ph), c.z + r[2] * uz))
    for i in range(rings):
        for s in range(segments):
            a = i * segments + s
            b = i * segments + (s + 1) % segments
            faces.append((a, b, b + segments, a + segments))
    ob = Z.link(Z.mesh_from(name, verts, faces), mat)
    return outlined(ob, line) if line else ob


def ears(mat, z=0.5, size=(0.07, 0.1, 0.13), forward=0.0):
    for side in (-1, 1):
        x = Z.HEAD_R[0] * _taper((z - Z.HEAD_C[2]) / Z.HEAD_R[2]) * 0.97
        ball(f"Ear{side}", (side * x, Z.HEAD_C[1] + 0.02 + forward, z), size, mat, line=0.012)


def nose(mat, z=0.44, size=(0.035, 0.04, 0.04)):
    """Nariz pequeno (o Z.render_all procura um objeto chamado "Nose")."""
    ob = Z.ellipsoid("Nose", (0, Z.face_y(0, z) + 0.015, z), size, mat)
    return ob


# --------------------------------------------------------------------------- membros e mãos


def hand_shape(hand, mat, side, fist=True, n=4, scale=1.0):
    """Dedos presos à mão: punho fechado (nós dos dedos + polegar) ou mão aberta em leque."""
    if fist:
        for i in range(n):
            x = (i - (n - 1) / 2) * 0.5
            k = Z.ellipsoid(f"Knuckle{hand.name}{i}", (x, -0.78, 0.18 - 0.05 * abs(i - 1.5)), (0.3, 0.32, 0.3), mat)
            k.parent = hand
        th = Z.ellipsoid(f"Thumb{hand.name}", (0.55 * side * -1, -0.5, 0.4), (0.3, 0.42, 0.3), mat)
        th.parent = hand
    else:
        import skin_common as C

        C.fingers(hand, mat, side, n=n, length=1.6 * scale, thick=0.24)
        th = Z.ellipsoid(f"Thumb{hand.name}", (-0.8 * side, -0.4, 0.2), (0.28, 0.28, 0.7), mat)
        th.parent = hand


def arms(loop, upper, lower, hand, band=None, sleeve_cap=None, bicep=0.13, forearm=0.1, wrist=0.085, fist=True, hand_scale=1.0, animate_right=True):
    """Braços com músculo no lugar dos tubos do molde. Mesmo esqueleto: pivô no ombro (Z.RIG["arm"], ["arm_r"])."""
    pivots = {}
    parts_by_side = {}
    for side in (-1, 1):
        sh = Vector((0.3 * side, 0.0, -0.08))
        el = Vector((0.56 * side, -0.07, -0.25))
        wr = Vector((0.72 * side, -0.1, -0.38))
        mid_u = (sh + el) / 2 + Vector((0.0, 0.0, 0.02))
        mid_l = (el + wr) / 2
        tag = "L" if side < 0 else "R"
        parts = [
            ball(f"Delt{tag}", sh + Vector((0.03 * side, 0, 0.0)), (bicep * 1.1,) * 3, upper, line=0.016),
            loft(f"Upper{tag}", [sh, mid_u, el], [bicep * 0.95, bicep * 1.08, bicep * 0.9], [bicep, bicep * 1.1, bicep * 0.92], upper, wide=(0, 1, 0)),
            loft(f"Fore{tag}", [el, mid_l, wr], [forearm * 1.05, forearm * 1.1, wrist], [forearm * 1.05, forearm * 1.1, wrist], lower, wide=(0, 1, 0)),
        ]
        if sleeve_cap is not None:
            cap_end = sh + (el - sh) * 0.55
            parts.append(loft(f"Sleeve{tag}", [sh, cap_end], [bicep * 1.2, bicep * 1.25], [bicep * 1.22, bicep * 1.27], sleeve_cap, wide=(0, 1, 0)))
        if band is not None:
            axis = (wr - el).normalized()
            ring = Z.torus(f"Band{tag}", wr + (el - wr) * 0.14, wrist * 1.22, wrist * 0.5, band)
            ring.rotation_euler = axis.to_track_quat("Z", "Y").to_euler()
            outlined(ring, 0.012)
            parts.append(ring)
        h = ball(f"Hand{tag}", (0.8 * side, -0.14, -0.45), (0.12 * hand_scale,) * 3, hand, line=0.014)
        hand_shape(h, hand, side, fist=fist, scale=hand_scale)
        parts.append(h)
        parts_by_side[side] = (parts, h)

    arm = Z.empty("ArmPivotL", Z.SHOULDER_L)
    arm.rotation_mode = "QUATERNION"
    parts, hand_l = parts_by_side[-1]
    for ob in parts:
        Z.parent_keep(ob, arm)
    Z.drive(hand_l, "location", 2, f"{Z.f(hand_l.location.z)}+0.015*{loop.sin(1, 2.0)}")

    parts_r, hand_r = parts_by_side[1]
    if animate_right:
        arm_r = Z.empty("ArmPivotR", (0.3, 0.0, -0.08))
        arm_r.rotation_mode = "QUATERNION"
        for ob in parts_r:
            Z.parent_keep(ob, arm_r)
        Z.RIG["arm_r"] = arm_r
    Z.RIG.update(arm=arm, hand=hand_l, hand_z=hand_l.location.z, hand_drivers=list(hand_l.animation_data.drivers))
    return hand_r


def legs(loop, mat, shoe, x=0.17, top=-0.5, knee=-0.85, foot=-1.2, thigh=0.15, ankle=0.12, shoe_scale=(0.17, 0.3, 0.12)):
    """Pernas com coxa larga que afina no tornozelo, presas ao quadril (balançam e chutam)."""
    Z.RIG["leg_cfg"] = dict(x=x, top=top, foot=foot)
    for i, side in enumerate((-1, 1)):
        hip = Z.empty(f"Hip{side}", (side * x, 0.0, top))
        Z.RIG.setdefault("hips", {})[side] = hip
        lx = side * (x + 0.01)
        leg = loft(
            f"Leg{side}",
            [(side * x, 0.0, top), (lx, -0.03, knee), (lx, -0.02, foot)],
            [thigh, thigh * 0.95, ankle],
            [thigh * 1.05, thigh * 0.98, ankle],
            mat,
            wide=(1, 0, 0),
            segments=18,
        )
        foot_ob = ball(f"Shoe{side}", (lx, -0.1, foot - 0.07), shoe_scale, shoe, line=0.016)
        for ob in (leg, foot_ob):
            Z.parent_keep(ob, hip)
        Z.drive(hip, "rotation_euler", 0, f"0.14*{loop.sin(1, i * math.pi)}")


def boots(mat, trim=None, x=0.17, top=-1.0, foot=-1.2, radius=0.12):
    """Cano da bota preso ao quadril, com friso opcional no topo."""
    for side in (-1, 1):
        lx = side * (x + 0.01)
        shaft = loft(
            f"Boot{side}",
            [(lx, -0.03, top), (lx, -0.025, (top + foot) / 2), (lx, -0.02, foot)],
            [radius * 1.08] * 3,
            [radius * 1.12] * 3,
            mat,
            wide=(1, 0, 0),
            segments=18,
        )
        Z.parent_keep(shaft, Z.RIG["hips"][side])
        if trim is not None:
            ring = Z.torus(f"BootTrim{side}", (lx, -0.03, top), radius * 1.12, 0.035, trim)
            outlined(ring, 0.012)
            Z.parent_keep(ring, Z.RIG["hips"][side])


# --------------------------------------------------------------------------- instalação


def install(flat_colors=True):
    """Liga o rosto no formato novo da cabeça, o recolorir dos materiais de desenho e as cores sem tonalização do filme."""
    Z.face_y = _face_y
    original_set_color = Z.set_color

    def set_color(m, color):
        if "toon_shade" in m.keys():
            _paint(m, color)
        else:
            original_set_color(m, color)

    Z.set_color = set_color

    if flat_colors:
        original_scene = Z.setup_scene

        def setup(size, loop, fps):
            original_scene(size, loop, fps)
            view = bpy.context.scene.view_settings
            view.view_transform = "Standard"
            try:
                view.look = "None"
            except TypeError:
                pass

        Z.setup_scene = setup
