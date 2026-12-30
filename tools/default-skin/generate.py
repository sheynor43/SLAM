#!/usr/bin/env python3
"""Draws SLAM's default skin (ADR-0272) into assets/default-skin; its sounds are sounds.py's.

    python3 tools/default-skin/generate.py [output folder]

Every element is drawn here, none is taken from another skin. The letters are Exo 2 (OFL, in
assets/fonts). Needs rsvg-convert. The shards are seeded: the same script gives the same files."""
import math
import os
import random
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "../.."))
OUT = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "assets/default-skin"))
os.makedirs(OUT, exist_ok=True)
WORK = tempfile.mkdtemp(prefix="slam-skin-")
with open(f"{WORK}/fonts.conf", "w") as conf:
    conf.write(f'<?xml version="1.0"?><!DOCTYPE fontconfig SYSTEM "fonts.dtd"><fontconfig><dir>{ROOT}/assets/fonts</dir><cachedir>{WORK}</cachedir></fontconfig>')
ENV = dict(os.environ, FONTCONFIG_FILE=f"{WORK}/fonts.conf")

VIOLET, LIGHT, PALE, DARK = "#a46cf5", "#b98bff", "#d0b4fb", "#0b0812"
# The way the ranks are cut, and their leading, middle and last colour and how rich they are.
CUT = -58
RANKS = {"X": ("#fff6d8", "#ffcf4a", "#ff8a3c", 5), "XH": ("#ffffff", "#cfd9f2", "#8f7bff", 5),
         "S": ("#fff0c2", "#ffc83d", "#ff7a4a", 4), "SH": ("#ffffff", "#c3cfec", "#7f8cff", 4),
         "A": ("#e2ffee", "#5fe6a4", "#1fa6a0", 3), "B": ("#e4f4ff", "#5cb8ff", "#5a6cff", 2),
         "C": ("#ffeeda", "#ffab5c", "#e8604a", 1), "D": ("#ffdfe6", "#ff5c84", "#9a2a6a", 0)}
BLURS = "".join(f'<filter id="b{n}" x="-60%" y="-60%" width="220%" height="220%"><feGaussianBlur stdDeviation="{n}"/></filter>' for n in (2, 4, 8, 14, 24))


def put(name, w, h, body, defs=""):
    svg = f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}"><defs>{BLURS}{defs}</defs>{body}</svg>'
    subprocess.run(["rsvg-convert", "-o", os.path.join(OUT, f"{name}@2x.png")], input=svg.encode(), env=ENV, check=True)


def text(t, x, y, size, weight, fill, extra=""):
    return f'<text x="{x}" y="{y}" font-family="&apos;Exo 2&apos;" font-weight="{weight}" font-size="{size}" fill="{fill}" text-anchor="middle" {extra}>{t}</text>'


def slant(x, body, lean=8):
    return f'<g transform="translate({x} 0) skewX({-lean})">{body}</g>'


def ring(c, r, width, colour="#fff", opacity=1.0, extra=""):
    return f'<circle cx="{c}" cy="{c}" r="{r}" fill="none" stroke="{colour}" stroke-width="{width}" stroke-opacity="{opacity}" {extra}/>'


def disc(c, r, fill, opacity=1.0, extra=""):
    return f'<circle cx="{c}" cy="{c}" r="{r}" fill="{fill}" fill-opacity="{opacity}" {extra}/>'


def glow(body, blur=8, opacity=.7):
    return f'<g filter="url(#b{blur})" opacity="{opacity}">{body}</g>'


def polar(r, a):
    return r * math.cos(math.radians(a)), r * math.sin(math.radians(a))


def arc(r, a0, a1):
    (x0, y0), (x1, y1) = polar(r, a0), polar(r, a1)
    return f"M{x0:.2f} {y0:.2f}A{r} {r} 0 {1 if (a1 - a0) % 360 > 180 else 0} 1 {x1:.2f} {y1:.2f}"


def objects():
    c = 128
    dark = '<radialGradient id="d" cx=".5" cy=".4" r=".65"><stop offset="0" stop-color="#565656"/><stop offset=".75" stop-color="#2c2c2c"/><stop offset="1" stop-color="#3c3c3c"/></radialGradient>'
    # Tinted with the combo's colour: the ring takes it whole, the middle stays dark.
    put("hitcircle", 256, 256, disc(c, 108, "url(#d)", .96) + ring(c, 100, 17), dark)
    put("hitcircleoverlay", 256, 256, ring(c, 113, 5) + ring(c, 88, 2, opacity=.22))
    put("hitcircleselect", 256, 256, ring(c, 112, 9))
    put("approachcircle", 256, 256, ring(c, 120, 6))
    # The slider simply ends.
    put("sliderendcircle", 2, 2, "")
    put("sliderendcircleoverlay", 2, 2, "")
    ball = '<radialGradient id="k" cx=".36" cy=".3" r=".9"><stop offset="0" stop-color="#efe4ff"/><stop offset=".55" stop-color="#a46cf5"/><stop offset="1" stop-color="#6230c4"/></radialGradient>'
    put("sliderb0", 236, 236, disc(118, 90, "url(#k)") + ring(118, 95, 8) + disc(118, 26, "#fff", .95), ball)
    put("sliderfollowcircle", 518, 518, disc(259, 224, VIOLET, .12) + glow(ring(259, 226, 10, VIOLET), 14) + ring(259, 226, 9, PALE))
    put("sliderscorepoint", 32, 32, '<path d="M16 5L23 16L16 27L9 16Z" fill="#fff"/>')
    put("reversearrow", 156, 156, '<path d="M114 78L64 40L78 78L64 116Z" fill="#fff"/><path d="M56 34L70 78L56 122L42 122L56 78L42 34Z" fill="#cbb0f5" fill-opacity=".9"/>')
    put("followpoint", 48, 48, '<path d="M8 27L36 20L40 24L36 28Z" fill="#fff" fill-opacity=".8"/>')
    put("lighting", 368, 368, '<circle cx="184" cy="184" r="184" fill="url(#l)"/>', '<radialGradient id="l"><stop offset="0" stop-color="#fff" stop-opacity=".75"/><stop offset=".6" stop-color="#fff" stop-opacity=".18"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></radialGradient>')
    put("cursor", 152, 152, glow(disc(76, 38, VIOLET), 8, .6) + ring(76, 40, 5, LIGHT) + disc(76, 28, "#fff"))
    put("cursormiddle", 8, 8, "")
    put("cursortrail", 44, 44, glow(disc(22, 10, "#b58cff", .6), 4, 1))
    put("cursor-smoke", 64, 64, glow(disc(32, 12, PALE, .8), 8, 1))


def numbers():
    # No overlap is asked for: other skins may take these numbers without this one's settings.
    def font(prefix, size, h, base, weight, widths, glyphs, shadow=False):
        for key, ch in glyphs.items():
            w = widths.get(key, widths["0"])
            under = text(ch, 0, base + 3, size, weight, "#000", 'fill-opacity=".35"') if shadow else ""
            put(f"{prefix}-{key}", w, h, slant(w / 2 + base * math.tan(math.radians(8)) - h * .07, under + text(ch, 0, base, size, weight, "#fff")))
    tens = {str(i): str(i) for i in range(10)}
    signs = {"comma": ",", "dot": ".", "percent": "%", "x": "x"}
    font("default", 100, 104, 86, 800, {"0": 62, "1": 40, "4": 64, "7": 56}, tens)
    font("score", 100, 92, 82, 700, {"0": 62, "1": 40, "7": 56, "comma": 26, "dot": 26, "percent": 92, "x": 60}, {**tens, **signs, "pp": "pp"} | {}, True)
    font("scoreentry", 29, 28, 24, 700, {"0": 20, "1": 13, "comma": 10, "dot": 10, "percent": 28, "x": 19}, {**tens, **signs})
    put("score-pp", 124, 122, slant(76, text("pp", 0, 82, 92, 700, "#fff")))


def judgements():
    for n, w, t, col in (("hit300", 200, "300", "#b7a4ff"), ("hit300k", 200, "300", "#b7a4ff"), ("hit300g", 200, "300", "#ff9fd2"),
                         ("hit100", 200, "100", "#5fe6a4"), ("hit100k", 200, "100", "#5fe6a4"), ("hit50", 150, "50", "#ffb95c")):
        light = slant(w / 2 + 12, text(t, 0, 88, 74, 800, col))
        put(n, w, 120, glow(light, 8, .8) * 2 + slant(w / 2 + 12, text(t, 0, 88, 74, 800, "#fff")))
    cross = '<path d="M26 30L44 24L116 110L100 116Z M112 26L96 30L24 114L42 116Z" fill="#ff5c84"/>'
    put("hit0", 140, 140, glow(cross, 8, .8) + cross)
    small = lambda col: glow(f'<path d="M9 9L23 23M23 9L9 23" stroke="{col}" stroke-width="5"/>', 2, .8) + f'<path d="M9 9L23 23M23 9L9 23" stroke="{col}" stroke-width="4" stroke-linecap="round"/>'
    put("sliderendmiss", 32, 32, small("#ff9ab2"))
    put("slidertickmiss", 32, 32, small("#ff5c84"))
    for n, col in (("300", "#cbb0f5"), ("100", "#5fe6a4"), ("50", "#ffb95c")):
        put(f"particle{n}", 34, 34, f'<path d="M17 10L24 22L11 23Z" fill="{col}" fill-opacity=".6"/>')


def spinner():
    put("spinner-bottom", 1334, 1334, disc(667, 575, DARK, .6))
    put("spinner-top", 1334, 1334, glow(ring(667, 560, 26, VIOLET), 24, .8) + ring(667, 560, 20, "#cbb0f5") + ring(667, 516, 4, opacity=.4)
        + "".join(f'<path transform="rotate({a} 667 667)" d="M667 128L679 156H655Z" fill="#fff" fill-opacity=".9"/>' for a in range(0, 360, 30)))
    put("spinner-middle", 1378, 1378, ring(689, 600, 5, opacity=.6))
    put("spinner-middle2", 34, 34, disc(17, 11, "#fff"))
    put("spinner-glow", 1704, 1704, '<circle cx="852" cy="852" r="840" fill="url(#w)"/>', '<radialGradient id="w"><stop offset=".55" stop-color="#fff" stop-opacity="0"/><stop offset=".72" stop-color="#fff" stop-opacity=".5"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></radialGradient>')
    put("spinner-circle", 1332, 1332, ring(666, 520, 12, PALE) + f'<path d="M666 150L700 230H632Z" fill="#fff"/>')
    put("spinner-approachcircle", 760, 760, ring(380, 370, 7))
    put("spinner-rpm", 560, 112, f'<path d="M20 0H540L520 112H0Z" fill="{DARK}" fill-opacity=".7"/>' + text("RPM", 90, 70, 38, 700, "#fff", 'fill-opacity=".7"'))
    for n, t in (("spinner-clear", "CLEAR"), ("spinner-spin", "SPIN")):
        word = slant(344, text(t, 0, 132, 112, 800, "%s", 'letter-spacing="8"'))
        put(n, 640, 200, glow(word % VIOLET, 14, .9) + word % "#fff")
    put("spinner-warning", 256, 256, ring(128, 100, 8, "#ffb95c") + text("!", 128, 178, 140, 800, "#ffb95c"))


def hud():
    # The bar is 1290 by 20 at 24, 24: it has a marker, so the game does not tint it.
    put("scorebar-bg", 1390, 88, f'<path d="M20 16H1326L1318 52H12Z" fill="{DARK}" fill-opacity=".72"/>')
    put("scorebar-colour", 1290, 20, '<path d="M4 0H1290L1286 20H0Z" fill="url(#g)"/>', '<linearGradient id="g"><stop offset="0" stop-color="#7a3ff0"/><stop offset=".7" stop-color="#b98bff"/><stop offset="1" stop-color="#fff"/></linearGradient>')
    put("scorebar-marker", 48, 48, '<path d="M30 2L38 2L18 46L10 46Z" fill="#fff"/>')
    put("inputoverlay-background", 386, 110, f'<rect width="386" height="110" rx="16" fill="{DARK}" fill-opacity=".45"/>')
    put("inputoverlay-key", 86, 92, '<path d="M14 6H80L72 86H6Z" fill="#fff" fill-opacity=".94"/><path d="M8 78H73L72 86H6Z" fill="#a46cf5"/>')
    chevron = lambda x, o: f'<path d="M{x} 40L{x + 76} 129L{x} 218L{x + 34} 218L{x + 110} 129L{x + 34} 40Z" fill="#ff5c84" fill-opacity="{o}"/>'
    put("play-warningarrow", 334, 258, glow(chevron(170, 1), 14, .8) + chevron(30, .35) + chevron(100, .65) + chevron(170, 1))
    for n, col, mark in (("section-pass", "#5fe6a4", '<path d="M150 238L212 298L326 172" fill="none" stroke="{c}" stroke-width="34" stroke-linejoin="round" stroke-linecap="round"/>'),
                         ("section-fail", "#ff5c84", '<path d="M168 168L302 302M302 168L168 302" fill="none" stroke="{c}" stroke-width="34" stroke-linecap="round"/>')):
        body = ring(235, 178, 14, col) + mark.format(c=col)
        put(n, 470, 470, glow(body, 24, .8) + body)
    for n, w, t, size in (("count3", 400, "3", 420), ("count2", 400, "2", 420), ("count1", 400, "1", 420), ("go", 760, "GO!", 330), ("ready", 1300, "READY", 330)):
        word = slant(w / 2 + 36, text(t, 0, 350, size, 900, "%s"))
        put(n, w, 480, glow(word % VIOLET, 24, .9) + word % "url(#h)", '<linearGradient id="h" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff"/><stop offset="1" stop-color="#cbb0f5"/></linearGradient>')
    for n, w, h in (("scoreboard-explosion-1", 78, 210), ("scoreboard-explosion-2", 84, 146)):
        put(n, w, h, f'<ellipse cx="0" cy="{h / 2}" rx="{w * .9}" ry="{h * .42}" fill="url(#x)"/>', f'<radialGradient id="x"><stop offset="0" stop-color="{PALE}" stop-opacity=".9"/><stop offset="1" stop-color="{VIOLET}" stop-opacity="0"/></radialGradient>')


def menus():
    """What stable's menus draw of a skin."""
    for n, icon in (("mode", '<circle cx="{x}" cy="78" r="26" fill="none" stroke="#fff" stroke-width="7"/><circle cx="{x}" cy="78" r="8" fill="#fff"/>'),
                    ("mods", '<path d="M{x} 46L{r} 100H{l}Z" fill="none" stroke="#fff" stroke-width="7" stroke-linejoin="round"/>'),
                    ("random", '<path d="M{l} 60H{r}M{l} 96H{r}" stroke="#fff" stroke-width="7" stroke-linecap="round"/><circle cx="{x}" cy="78" r="7" fill="#fff"/>'),
                    ("options", '<path d="M{l} 56H{r}M{l} 78H{r}M{l} 100H{r}" stroke="#fff" stroke-width="7" stroke-linecap="round"/>')):
        w = {"mode": 176, "mods": 148, "random": 148, "options": 154}[n]
        for over, plate, op in (("", DARK, .82), ("-over", VIOLET, .9)):
            body = icon.format(x=w / 2, l=w / 2 - 30, r=w / 2 + 30)
            put(f"selection-{n}{over}", w, 180, f'<path d="M14 14H{w}L{w - 14} 166H0Z" fill="{plate}" fill-opacity="{op}"/>{body}' + text(n.upper(), w / 2, 144, 22, 700, "#fff", 'fill-opacity=".85"'))
    put("back-button-layer", 320, 116, f'<path d="M0 0H320L296 116H0Z" fill="{VIOLET}" fill-opacity=".9"/>')
    put("levelbar-bg", 400, 28, f'<path d="M6 0H400L394 28H0Z" fill="{DARK}" fill-opacity=".7"/>')
    put("levelbar", 400, 28, f'<path d="M6 0H400L394 28H0Z" fill="{LIGHT}"/>')
    put("user-bg", 660, 172, f'<path d="M18 0H660L642 172H0Z" fill="{DARK}" fill-opacity=".6"/>')
    for n, size, col in (("star", 92, "#ffcf4a"), ("star2", 66, "#fff"), ("star3", 96, PALE)):
        k = size / 100
        put(n, size, size, f'<path transform="scale({k})" d="M50 6L93 84L7 84Z" fill="{col}"/>')


def ranks():
    """A letter cut by a slit of light, its halves slipped; the higher the rank, the more of the
    broken ring and the shards around it."""
    tx, ty = polar(1, CUT)
    nx, ny = polar(1, CUT + 90)

    def half(side, gap, r=2000):
        o = side * gap
        pts = [(tx * r + nx * o, ty * r + ny * o), (-tx * r + nx * o, -ty * r + ny * o), (-tx * r + side * nx * r, -ty * r + side * ny * r), (tx * r + side * nx * r, ty * r + side * ny * r)]
        return " ".join(f"{x:.2f},{y:.2f}" for x, y in pts)
    for name, (hi, mid, low, rich) in RANKS.items():
        letter = {"X": "SS", "XH": "SS", "SH": "S"}.get(name, name)
        rng = random.Random(name)
        for suffix, w, h in (("", 760, 800), ("-small", 72, 76)):
            k, c, cy = h / 800, w / 2, h / 2
            size = (560 if letter == "SS" else 660) * k * (1.12 if suffix else 1)
            spacing = f'letter-spacing="{-size * .10 if letter == "SS" else 0:.1f}"'
            defs = (f'<linearGradient id="m" x1="0" y1="0" x2=".25" y2="1"><stop offset="0" stop-color="{hi}"/><stop offset=".42" stop-color="{mid}"/><stop offset="1" stop-color="{low}"/></linearGradient>'
                    f'<linearGradient id="e" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff"/><stop offset="1" stop-color="{mid}" stop-opacity=".2"/></linearGradient>')
            base = cy + size * .355
            at = c - size * .05 if letter == "SS" else c
            glyph = lambda fill, extra="": slant(at + base * math.tan(math.radians(8)), text(letter, 0, base, size, 900, fill, f"{spacing} {extra}"))
            body = glyph(low, f'dy="{14 * k:.1f}" dx="{8 * k:.1f}" opacity=".55"') + glyph("url(#m)", f'stroke="url(#e)" stroke-width="{12 * k:.1f}" stroke-linejoin="round" paint-order="stroke"')
            inner = f'<g transform="translate({-c} {-cy})">{body}</g>'
            slip, gap = ((26, 9) if suffix else (17, 5))
            halves = ""
            for i, side in ((0, 1), (1, -1)):
                defs += f'<clipPath id="h{i}"><polygon points="{half(side, gap * k)}"/></clipPath>'
                halves += f'<g transform="translate({side * slip * k * tx:.2f} {side * slip * k * ty:.2f})"><g clip-path="url(#h{i})">{inner}</g></g>'
            out = ""
            if not suffix:
                if rich:
                    halo = "".join(f'<path d="{arc(352, CUT + g + 9, CUT + g + 171)}" fill="none" stroke="{mid}" stroke-width="{4 + rich * 1.6}" stroke-opacity=".85"/>' for g in (0, 180))
                    out += glow(halo, 14, .25 + rich * .1) + halo
                if rich >= 3:
                    out += "".join(f'<path d="{arc(326, CUT + g, CUT + g + 40)}" fill="none" stroke="{hi}" stroke-width="3" stroke-opacity=".7"/>' for g in (14, 126, 194, 306))
                for _ in range(rich * 5):
                    x, y = polar(rng.uniform(235, 372), CUT + rng.choice((0, 180)) + rng.gauss(0, 24))
                    z, t = rng.uniform(9, 30), rng.uniform(0, 360)
                    p = [polar(z * f, t + q) for f, q in ((1.3, 0), (.6, 118), (.75, 230))]
                    out += '<polygon points="' + " ".join(f"{x + px:.1f},{y + py:.1f}" for px, py in p) + f'" fill="{rng.choice((hi, mid, mid, low))}" fill-opacity="{rng.uniform(.6, 1):.2f}"/>'
                out += glow(f'<g transform="translate({-c} {-cy})">{glyph(mid)}</g>', 24, .28 + rich * .07)
            out += halves
            if not suffix:
                a, b = polar(440, CUT), polar(440, CUT + 180)
                slit = f'<path d="M{a[0]:.1f} {a[1]:.1f}L{nx * 8:.1f} {ny * 8:.1f}L{b[0]:.1f} {b[1]:.1f}L{-nx * 8:.1f} {-ny * 8:.1f}Z" fill="{hi}"/>'
                out += glow(slit, 4, .8) + slit
            put(f"ranking-{name}{suffix}", w, h, f'<g transform="translate({c} {cy})">{out}</g>', defs)


def ranking():
    """Stable's results screen: the panel the score and the counts sit on, its labels, the title,
    the retry button, the health graph's plate and the full combo's banner. The panel's rows are
    where stable puts the score, the three rows of hits and the combo and accuracy (ADR-0313)."""
    w, h = 1244, 1010
    # One unit of stable's 640x480 design is 1010/317 pixels of the panel.
    u = h / 317
    rows = "".join(f'<path d="M24 {y * u:.0f}H{w - 60}" stroke="{PALE}" stroke-opacity=".16" stroke-width="3"/>' for y in (129, 189, 243))
    body = (f'<path d="M0 0H{w - 28}Q{w} 0 {w - 6} 28L{w - 54} {h - 28}Q{w - 60} {h} {w - 88} {h}H0Z" fill="{DARK}" fill-opacity=".78"/>'
            f'<path d="M0 0H{w - 28}Q{w} 0 {w - 6} 28L{w - 22} {70 * u:.0f}H0Z" fill="{VIOLET}" fill-opacity=".14"/>'
            f'<path d="M0 {70 * u:.0f}H{w - 22}" stroke="{VIOLET}" stroke-width="6" stroke-opacity=".8"/>'
            f'{rows}<path d="M{205 * u:.0f} {78 * u:.0f}V{240 * u:.0f}" stroke="{PALE}" stroke-opacity=".16" stroke-width="3"/>')
    put("ranking-panel", w, h, body)
    for name, word, lw, lh, size in (("maxcombo", "MAX COMBO", 324, 100, 44), ("accuracy", "ACCURACY", 384, 116, 56)):
        put(f"ranking-{name}", lw, lh, slant(14, text(word, lw / 2 - 14, lh * .72, size, 800, PALE, 'letter-spacing="2"'), 6))
    word = slant(300, text("RESULTS", 0, 122, 132, 900, "%s"))
    put("ranking-title", 600, 160, glow(word % VIOLET, 14, .8) + word % "#fff")
    put("ranking-retry", 760, 190, f'<path d="M40 0H760L720 190H0Z" fill="{VIOLET}" fill-opacity=".9"/>' + slant(380, text("RETRY", 0, 128, 104, 800, "#fff")))
    grid = "".join(f'<path d="M20 {y}H594" stroke="{PALE}" stroke-opacity=".12" stroke-width="2"/>' for y in (68, 137, 206))
    put("ranking-graph", 614, 274, f'<rect x="0" y="0" width="614" height="274" rx="18" fill="{DARK}" fill-opacity=".7"/>{grid}')
    # The overlay turning behind the letter: soft rays round a faint ring.
    c = 450
    rays = "".join(f'<path d="M{c} {c}L{c + polar(440, a - 4)[0]:.1f} {c + polar(440, a - 4)[1]:.1f}L{c + polar(440, a + 4)[0]:.1f} {c + polar(440, a + 4)[1]:.1f}Z" fill="url(#r)"/>' for a in range(0, 360, 20))
    put("ranking-background-overlay", 900, 900, rays + ring(c, 300, 6, PALE, .25),
        f'<radialGradient id="r" cx="{c}" cy="{c}" r="440" gradientUnits="userSpaceOnUse"><stop offset=".3" stop-color="{LIGHT}" stop-opacity=".45"/><stop offset="1" stop-color="{VIOLET}" stop-opacity="0"/></radialGradient>')
    word = slant(311, text("PERFECT", 0, 128, 120, 900, "%s"))
    put("ranking-perfect", 622, 176, glow(word % "#ffcf4a", 14, .9) + word % "url(#p)", '<linearGradient id="p" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff6d8"/><stop offset="1" stop-color="#ffcf4a"/></linearGradient>')


SETTINGS = """[General]
Name: SLAM
Author: SLAM
Version: 2.7
CursorRotate: 0
AllowSliderBallTint: 0

[Colours]
Combo1: 164,108,245
Combo2: 255,111,184
Combo3: 92,184,255
Combo4: 255,176,92
SliderBorder: 232,222,250
SliderTrackOverride: 18,12,30
"""

if __name__ == "__main__":
    for part in (objects, numbers, judgements, spinner, hud, menus, ranks, ranking):
        part()
    with open(os.path.join(OUT, "skin.ini"), "w") as ini:
        ini.write(SETTINGS)
    print(OUT)
