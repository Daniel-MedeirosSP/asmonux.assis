"""Gera a skin "Orko" em 3D (mago de chapéu vermelho, rosto escuro, cachecol roxo e olhos amarelos).

Reaproveita do build_zefiro_skin.py a geometria, as animações, as rotinas do dia (café, almoço, jantar,
água), a cena e o render; aqui só mudam o personagem, o rosto (olhos amarelos, boca escondida pelo
cachecol) e os efeitos de cada humor. Gera o mesmo conjunto de arquivos: <humor>.webp + <rotina>.webp.

Uso (headless):
    blender -b --factory-startup --python scripts/blender/build_orko_skin.py -- \
        --out src/avatars/skins/orko --blend assets/blender/orko.blend [--size 384] [--frames 48] [--fps 16]
"""

import math
import os
import shutil
import sys
import tempfile

try:
    HERE = os.path.dirname(os.path.abspath(__file__))
except NameError:  # pragma: no cover - blender sem __file__
    HERE = os.path.abspath("scripts/blender")
sys.path.insert(0, HERE)

import bpy  # noqa: E402
from mathutils import Vector  # noqa: E402

import build_zefiro_skin as Z  # noqa: E402
import skin_common as C  # noqa: E402
import toon_common as T  # noqa: E402

# Cabeça escura e redonda sob o chapéu; olhos amarelos ovais e juntos; a boca fica sob o cachecol.
T.set_head((0.0, 0.0, 0.55), (0.55, 0.5, 0.52), jaw=0.2)
Z.EYE_X, Z.EYE_Z, Z.EYE_R = 0.17, 0.62, (0.1, 0.085, 0.125)
Z.MOUTH_Z = 0.2
C.tilt_lids(10)
SCARF_TOP = 0.45
FLAT = Z.HEAD_R[1] / Z.HEAD_R[0]


def head_r(z):
    """Raio da cabeça (em x) na altura z, com o queixo afunilado; o cachecol segue esse contorno."""
    uz = (z - Z.HEAD_C[2]) / Z.HEAD_R[2]
    return Z.HEAD_R[0] * T._taper(uz) * math.sqrt(max(0.0, 1 - uz * uz))


SCARF_FRONT = -(head_r(Z.MOUTH_Z) + 0.06) * FLAT
Z.mouth_point = lambda depth=0.02: Vector((0.0, SCARF_FRONT + depth, Z.MOUTH_Z))

EYE_YELLOW = "#ffd21f"
SCARF = "#b988d6"
# Humores com olhos desenhados (traços amarelos) em vez dos globos oculares.
STROKE_EYES = {"smile", "migraine"}
# Cor dos olhos e do cachecol por humor: (olhos, cachecol).
TINT = {
    "angry": ("#ff5a3c", SCARF),
    "nauseous": ("#c9e65a", "#a5cf8a"),
    "flu": ("#ffb347", "#d98fb5"),
}


def build(loop):
    C.clear_scene()
    mat = Z.material
    t = T.toon

    M = {
        "robe": t("Robe", "#ee2a63", shade=0.62, light=1.12),
        "robe_dark": t("RobeDark", "#b3173f", shade=0.6, light=1.05),
        "ring": t("Ring", "#17101a", shade=0.9, light=1.0),
        "hat": t("Hat", "#ee2a2f", shade=0.58, light=1.12),
        "brim": t("Brim", "#b81b24", shade=0.6, light=1.05),
        "skin": t("Face", "#0b0710", shade=0.9, light=1.0),
        "ear": t("Ear", "#9ec3f0", shade=0.7, light=1.1),
        "hand": t("Hand", "#a9c9f5", shade=0.7, light=1.1),
        "scarf": t("Scarf", SCARF, shade=0.62, light=1.12),
        "scarf_dark": t("ScarfDark", "#8d5fb0", shade=0.7, light=1.05),
        "scarf_bump": t("ScarfBump", "#a974c9", shade=0.7, light=1.05),
        "white": mat("EyeYellow", EYE_YELLOW, rough=0.3, emission=1.0),
        "iris": Z.iris_material("Iris", "#07040a", "#120a18", "#1c1022", "#07040a"),
        "shine": mat("Shine", "#ffffff", emission=3.0),
        "lash": mat("Lash", "#0b0710", rough=0.7),
        "glow": mat("Glow", "#ffe14d", rough=0.3, emission=2.5),
        "eyeglow": mat("EyeGlow", EYE_YELLOW, rough=0.3, emission=2.0),
        "gold": mat("Gold", "#f2b01e", rough=0.28, metal=1.0),
        "spark": mat("Spark", "#a5f3fc", rough=0.3, emission=2.0),
        "tear": mat("Tear", "#7cc4ff", rough=0.05, coat=1.0, emission=0.4),
        "steam": mat("Steam", "#e8edf5", rough=0.9, sheen=0.5),
        "bolt": mat("Bolt", "#facc15", rough=0.3, emission=2.2),
        "sweat": mat("Sweat", "#8fdcff", rough=0.05, coat=1.0, emission=0.3),
        "thermo": mat("Thermo", "#f1f5f9", rough=0.2, coat=1.0),
        "red": mat("Red", "#e5383b", rough=0.4, sss=0.2),
        "hair": mat("Bubble", "#f3f5fa", rough=0.75, sheen=0.6),
    }

    # Túnica rosa-avermelhada, redonda, sem pernas (ele flutua); a barra ondula. "O" preto no peito.
    profile = Z.catmull(
        [(0.0, 0.08), (0.28, 0.08), (0.42, -0.04), (0.56, -0.3), (0.62, -0.55), (0.62, -0.8), (0.56, -1.0), (0.4, -1.15), (0.18, -1.24), (0.0, -1.28)]
    )
    robe = T.lathe("Robe", profile, M["robe"], flat_y=0.85, line=0.02)
    Z.animate_robe(robe, loop)
    ring = Z.torus("ORing", (0, -0.53, -0.3), 0.17, 0.06, M["ring"], scale=(0.9, 1.2, 0.75), rot=(math.radians(73), 0, 0))
    T.outlined(ring, 0.008)

    # Mangas largas em sino com punho escuro e mãos azul-claras de dedos longos abertos.
    T.arms(loop, M["robe"], M["robe"], M["hand"], band=M["robe_dark"], bicep=0.15, forearm=0.16, wrist=0.15, fist=False, hand_scale=1.1)

    # Cabeça escura (o vazio sob o chapéu) e orelhas azuis pontudas saindo dos lados do chapéu.
    T.head("Head", M["skin"], line=0.012)
    for side in (-1, 1):
        T.blade(f"Ear{side}", (side * 0.46, 0.02, 0.58), (side * 1.12, 0.06, 1.12), 0.14, 0.05, M["ear"], bend=(side * 0.0, 0.0, 0.12), line=0.012)

    # Cachecol roxo grosso cobrindo a boca, com dobras.
    zs = (0.08, 0.14, 0.22, 0.3, 0.38, SCARF_TOP)
    scarf_profile = [(0.0, 0.0), (0.12, 0.02)] + [(head_r(z) + 0.065, z) for z in zs]
    T.lathe("Scarf", Z.catmull(scarf_profile, steps=2), M["scarf"], flat_y=FLAT, line=0.014)
    for z in (0.17, 0.3):
        T.outlined(Z.torus(f"ScarfFold{z}", (0, 0, z), head_r(z) + 0.075, 0.045, M["scarf_dark"], scale=(1.0, FLAT, 1.0)), 0.01)
    T.outlined(Z.torus("ScarfRim", (0, 0, SCARF_TOP), head_r(SCARF_TOP) + 0.062, 0.04, M["scarf"], scale=(1.0, FLAT, 1.0)), 0.01)

    # Chapéu vermelho mole e pontudo, com a ponta caída para a direita e balançando.
    hat_path, hat_rx, hat_ry = [], [], []
    for i in range(16):
        u = i / 15
        hat_path.append((0.8 * u**2.0, 0.05, 0.8 + 1.4 * u - 0.45 * u**3))
        r = 0.6 * (1 - u) ** 0.85 + 0.015
        hat_rx.append(r)
        hat_ry.append(r * 0.95)
    hat = T.loft("Hat", hat_path, hat_rx, hat_ry, M["hat"], wide=(1, 0, 0), segments=32)
    T.outlined(Z.torus("Brim", (0, 0.04, 0.84), 0.66, 0.08, M["brim"], scale=(1, 0.95, 0.7)), 0.012)
    tip = T.ball("HatTip", hat_path[-1], (0.04, 0.04, 0.04), M["hat"], line=0.008)
    Z.animate_hat(hat, tip, loop)

    # Brilhos girando sob a túnica.
    for i, (x, z, r) in enumerate([(-0.25, -1.12, 0.05), (0.22, -1.22, 0.04), (0.05, -1.34, 0.035)]):
        s = Z.star(f"Spark{i}", (x, -0.3, z), r * 2, r, 0.03, M["spark"])
        ph = i * 2.1
        Z.drive(s, "location", 0, f"{Z.f(x)}+0.05*{loop.sin(1, ph)}")
        Z.drive(s, "location", 2, f"{Z.f(z)}+0.04*{loop.cos(1, ph)}")
        Z.drive(s, "rotation_euler", 1, f"frame*{Z.f(2 * math.pi / 5 * 2 / loop.n)}")
    return M


def build_expressions(M, loop):
    """Efeitos de cada humor. A boca fica sob o cachecol, então ela aparece como volume no tecido."""
    E = {mood: [] for mood in Z.MOODS}
    y_scarf = SCARF_FRONT + 0.005

    def bump(name, mat, radii):
        return Z.ellipsoid(name, (0, y_scarf, Z.MOUTH_Z), radii, mat)

    def eye_arc(name, x, h=0.07):
        return Z.face_stroke(name, Z.arc(x, Z.EYE_Z - 0.03, 0.2, h), 0.035, M["eyeglow"], lift=0.02)

    # listening: ondas sonoras do lado esquerdo.
    for i, r in enumerate((0.1, 0.17, 0.24)):
        x0 = -0.85 - i * 0.13
        pts = [(x0 - r * 0.45 * (1 - (2 * t - 1) ** 2), -0.4, 0.2 - r + 2 * r * t) for t in (0, 0.25, 0.5, 0.75, 1)]
        wave = Z.stroke(f"listenWave{i}", pts, 0.018, M["spark"], origin=(x0, -0.4, 0.2))
        Z.drive_scale(wave, f"1+0.18*{loop.sin(2, -i * 1.1)}")
        E["listening"].append(wave)

    # thinking: bolhas de pensamento subindo para a esquerda.
    for i, (x, z, r) in enumerate([(-0.72, 1.05, 0.045), (-0.9, 1.25, 0.065), (-1.12, 1.5, 0.1)]):
        bubble = Z.ellipsoid(f"thinkBubble{i}", (x, -0.4, z), (r, r * 0.8, r), M["hair"])
        Z.drive(bubble, "location", 2, f"{Z.f(z)}+0.025*{loop.sin(1, i * 1.3)}")
        Z.drive_scale(bubble, f"1+0.1*{loop.sin(2, i * 1.3)}")
        E["thinking"].append(bubble)

    # speaking: o cachecol incha e desincha no ritmo da fala.
    talk = f"(0.3+0.7*abs(sin(frame*{Z.f(math.pi * 6 / loop.n)}))*(0.55+0.45*abs(sin(frame*{Z.f(math.pi * 2 / loop.n)}))))"
    mouth = bump("speakMouth", M["scarf_bump"], (0.11, 0.03, 0.085))
    Z.drive(mouth, "scale", 2, f"0.085*{talk}")
    E["speaking"].append(mouth)

    # smile: olhos felizes (arcos), cachecol levantado pelo sorriso, estrelinhas girando.
    E["smile"] += [eye_arc("smileEye-1", -Z.EYE_X), eye_arc("smileEye1", Z.EYE_X)]
    E["smile"].append(bump("smileMouth", M["scarf_bump"], (0.17, 0.028, 0.05)))
    for i, (x, z) in enumerate([(-0.9, 1.05), (0.9, 0.7)]):
        spark = Z.star(f"smileSpark{i}", (x, -0.4, z), 0.09, 0.035, 0.03, M["glow"])
        Z.drive(spark, "rotation_euler", 1, f"frame*{Z.f(2 * math.pi / 5 * 2 / loop.n)}")
        Z.drive_scale(spark, f"1+0.25*{loop.sin(2, i * 2.0)}")
        E["smile"].append(spark)

    # cry: lágrimas escorrendo sobre o cachecol.
    for side in (-1, 1):
        x = side * (Z.EYE_X + 0.02)
        tear = Z.ellipsoid(f"cryTear{side}", Z.on_face(x, 0.42, 0.01), (0.035, 0.03, 0.055), M["tear"])
        drop = loop.saw(2, 0.25 if side > 0 else 0.0)
        zexpr = f"(0.44-0.3*{drop})"
        Z.drive(tear, "location", 2, zexpr)
        Z.drive(
            tear,
            "location",
            1,
            f"-{Z.f(Z.HEAD_R[1])}*sqrt(max(0, 1-{Z.f((x / Z.HEAD_R[0]) ** 2)}-pow(({zexpr}-{Z.f(Z.HEAD_C[2])})/{Z.f(Z.HEAD_R[2])}, 2)))-0.06",
        )
        Z.drive_scale(tear, f"0.6+0.6*min(1, 4*{drop})")
        E["cry"].append(tear)

    # angry: fumaça subindo dos lados do chapéu (os olhos ficam vermelhos).
    for side in (-1, 1):
        for j in range(3):
            puff = Z.ellipsoid(f"angrySteam{side}{j}", (side * 0.74, -0.25, 1.0), (0.08, 0.08, 0.08), M["steam"])
            rise = loop.saw(2, j / 3 + (0.5 if side > 0 else 0.0))
            Z.drive(puff, "location", 2, f"1.05+0.35*{rise}")
            Z.drive(puff, "location", 0, f"{Z.f(side * 0.72)}+{Z.f(side * 0.18)}*{rise}")
            Z.drive_scale(puff, f"0.5+0.7*sin(3.14159*{rise})")
            E["angry"].append(puff)

    # nauseous: cachecol e olhos esverdeados, gota de suor descendo.
    sweat = Z.ellipsoid("nausSweat", (0.5, -0.42, 0.75), (0.04, 0.03, 0.065), M["sweat"])
    Z.drive(sweat, "location", 2, f"0.8-0.18*{loop.saw(1)}")
    E["nauseous"].append(sweat)

    # flu: termômetro saindo do cachecol.
    E["flu"].append(
        Z.tube("fluThermo", [(0.05, -0.56, 0.31), (0.25, -0.68, 0.22), (0.42, -0.72, 0.14)], [0.022, 0.022, 0.022], M["thermo"], segments=10, subsurf=0)
    )
    E["flu"].append(Z.ellipsoid("fluBulb", (0.43, -0.72, 0.135), (0.035, 0.035, 0.035), M["red"]))

    # migraine: olhos espremidos > <, cachecol franzido, raios piscando em volta da cabeça.
    for side in (-1, 1):
        x = side * Z.EYE_X
        pts = [(x - side * 0.09, Z.EYE_Z + 0.07), (x + side * 0.07, Z.EYE_Z), (x - side * 0.09, Z.EYE_Z - 0.07)]
        E["migraine"].append(Z.face_stroke(f"migEye{side}", pts, 0.03, M["eyeglow"], lift=0.02))
    E["migraine"].append(bump("migMouth", M["scarf_bump"], (0.13, 0.03, 0.04)))
    for side in (-1, 1):
        x = side * 1.0
        pts = [(x, -0.4, 1.05), (x + side * 0.08, -0.4, 0.92), (x - side * 0.02, -0.4, 0.88), (x + side * 0.07, -0.4, 0.72)]
        bolt = Z.stroke(f"migBolt{side}", pts, 0.03, M["bolt"], origin=(x + side * 0.03, -0.4, 0.88))
        Z.drive_scale(bolt, f"0.8+0.35*abs({loop.sin(3, 0.0 if side > 0 else 1.3)})")
        E["migraine"].append(bolt)

    for obs in E.values():
        for ob in obs:
            ob.hide_render = ob.hide_viewport = True
    return E


def build_activity_faces(M):
    """Nas rotinas de comer, a boca é um volume no cachecol que abre e mastiga."""
    F = {name: [] for name in Z.ACTIVITIES}
    for name in ("lunch", "dinner"):
        mouth = Z.ellipsoid(f"{name}Mouth", (0, SCARF_FRONT + 0.005, Z.MOUTH_Z), (0.075, 0.03, 0.015), M["scarf_bump"])
        F[name].append(mouth)
        F[f"_{name}_mouth"] = mouth
    for name in Z.ACTIVITIES:
        for ob in F[name]:
            ob.hide_render = ob.hide_viewport = True
    return F


def set_look(M, mood):
    eyes_color, scarf_color = TINT.get(mood, (EYE_YELLOW, SCARF))
    Z.set_color(M["white"], eyes_color)
    Z.set_color(M["scarf"], scarf_color)


def render_all(M, E, eyes, P, F, loop, args):
    out_dir = os.path.abspath(args.out)
    os.makedirs(out_dir, exist_ok=True)
    only = {m.strip() for m in args.only.split(",") if m.strip()}
    work = args.keep_frames or tempfile.mkdtemp(prefix="orko-")
    for mood in Z.MOODS:
        if only and mood not in only:
            continue
        Z.reset_rig(Z.RIG, eyes)
        Z.show_only(E, mood)
        Z.show_only(P, None)
        Z.show_only(F, None)
        open_eyes = mood in Z.LIDS and mood not in STROKE_EYES
        for ob in Z.eye_objects(eyes):
            ob.hide_render = ob.hide_viewport = not open_eyes
        if open_eyes:
            Z.aim_eyes(eyes, *Z.LOOK[mood])
            Z.key_blink(eyes, mood, loop)
        set_look(M, mood)
        Z.render_loop(mood, out_dir, work, args, loop)

    for name in Z.ACTIVITIES:
        if only and name not in only:
            continue
        Z.reset_rig(Z.RIG, eyes)
        Z.show_only(E, None)
        Z.show_only(P, name)
        Z.show_only(F, name)
        for ob in Z.eye_objects(eyes):
            ob.hide_render = ob.hide_viewport = False
        for eye in eyes:
            eye["lid"].animation_data_clear()
        # A mão segura o objeto: sem a flutuação da mão, que o soltaria.
        for fc in Z.RIG["hand_drivers"]:
            fc.mute = True
        Z.RIG["hand"].location.z = Z.RIG["hand_z"]
        set_look(M, name)
        Z.bake_activity(name, Z.RIG, eyes, P, F, loop)
        Z.render_loop(name, out_dir, work, args, loop)
    if not args.keep_frames:
        shutil.rmtree(work, ignore_errors=True)

    # Deixa o .blend aberto no humor padrão.
    Z.reset_rig(Z.RIG, eyes)
    Z.show_only(E, "idle")
    Z.show_only(P, None)
    Z.show_only(F, None)
    for ob in Z.eye_objects(eyes):
        ob.hide_render = ob.hide_viewport = False
    Z.aim_eyes(eyes, *Z.LOOK["idle"])
    Z.key_blink(eyes, "idle", loop)
    set_look(M, "idle")


def main():
    args = Z.parse_args()
    loop = Z.Loop(args.frames)
    M = build(loop)
    eyes = Z.build_eyes(M)
    E = build_expressions(M, loop)
    P = Z.build_props(M, loop)
    F = build_activity_faces(M)
    Z.setup_scene(args.size, loop, args.fps)
    render_all(M, E, eyes, P, F, loop, args)
    if args.blend:
        os.makedirs(os.path.dirname(os.path.abspath(args.blend)), exist_ok=True)
        bpy.ops.wm.save_as_mainfile(filepath=os.path.abspath(args.blend), compress=True)
        print(f"[orko] blend -> {args.blend}")


T.install()

if __name__ == "__main__":
    main()
