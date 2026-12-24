#!/usr/bin/env python3
"""The sounds of SLAM's default skin (ADR-0272), made of oscillators and noise, no recordings:

    python3 tools/default-skin/sounds.py [output folder]

Needs numpy. The noise is seeded: the same script gives the same sounds. `LEVELS` is how loud
each is, matched by ear weight to what the hits, the music and the menus were balanced for."""
import os
import sys
import wave

import numpy as np

R = 44100
rng = np.random.default_rng(501)
HERE = os.path.dirname(os.path.abspath(__file__))
OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, "../../assets/default-skin")
os.makedirs(OUT, exist_ok=True)


def t(d):
    return np.arange(int(d * R)) / R


def env(d, decay, attack=.0006):
    x = t(d)
    return np.clip(x / attack, 0, 1) * np.exp(-x / decay)


def band(x, lo=None, hi=None, order=2):
    n = 2 * len(x)
    f = np.fft.rfftfreq(n, 1 / R) + 1e-9
    g = np.ones_like(f)
    if lo:
        g /= np.sqrt(1 + (lo / f) ** (2 * order))
    if hi:
        g /= np.sqrt(1 + (f / hi) ** (2 * order))
    return np.fft.irfft(np.fft.rfft(x, n) * g, n)[:len(x)]


def noise(d):
    return rng.standard_normal(int(d * R)) * .4


def tone(d, f0, f1=None, bend=.02, phase=0):
    f = (f1 or f0) + (f0 - (f1 or f0)) * np.exp(-t(d) / bend)
    return np.sin(2 * np.pi * np.cumsum(f) / R + phase)


def mix(d, *parts):
    y = np.zeros(int(d * R))
    for at, gain, x in parts:
        i = int(at * R)
        n = min(len(x), len(y) - i)
        y[i:i + n] += gain * x[:n]
    return y


def bell(d, f, decay, ratios=((1, 1), (2.003, .5), (2.99, .28), (4.21, .16), (5.43, .08))):
    """A glassy tone: its partials a little off, the high ones gone first."""
    return sum(g * tone(d, f * r) * env(d, decay / r ** .7) for r, g in ratios if f * r < R / 2.2)


def cymbal(d, decay, lo=3800):
    x = t(d)
    metal = sum(np.sign(np.sin(2 * np.pi * f * x + p)) for f, p in zip((317, 431, 547, 683, 811, 1013, 1291), rng.uniform(0, 6, 7))) / 7
    return band(noise(d) * 1.1 + metal * .5, lo, 15000) * env(d, decay, .001)


def click(d=.03, lo=1800, hi=9000, decay=.004):
    return band(noise(d), lo, hi) * env(d, decay, .0002)


def wide(y, seconds=.0, wet=.0, spread=.25):
    """Two channels: the high part differs a little, a short room after."""
    side = np.roll(band(y, 2500), 11) * spread
    out = np.stack([y + side, y - side], 1)
    if wet:
        n = int(seconds * R)
        tail = np.zeros((len(y) + n, 2))
        tail[:len(y)] = out
        for c in (0, 1):
            ir = band(rng.standard_normal(n) * np.exp(-6.9 * np.arange(n) / n), 500, 7500)
            ir /= np.sqrt((ir ** 2).sum())
            size = len(y) + n
            tail[:, c] += wet * np.fft.irfft(np.fft.rfft(y, 2 * size) * np.fft.rfft(ir, 2 * size))[:size]
        out = tail
    return out


def loudness(y):
    """The loudest tenth of a second, as the ear roughly weighs it."""
    y = y.mean(1) if y.ndim > 1 else y
    y = band(y, 300, 9000, 1)
    n = min(int(.1 * R), len(y))
    power = np.convolve(y ** 2, np.ones(n) / n, "valid")
    return float(np.sqrt(power.max()))


LEVELS = {
    "normal-hitnormal": 0.2404,
    "soft-hitnormal": 0.0579,
    "drum-hitnormal": 0.1265,
    "normal-hitclap": 0.4176,
    "soft-hitclap": 0.1946,
    "drum-hitclap": 0.2113,
    "normal-hitfinish": 0.0926,
    "soft-hitfinish": 0.168,
    "drum-hitfinish": 0.1798,
    "normal-hitwhistle": 0.2123,
    "soft-hitwhistle": 0.0951,
    "drum-hitwhistle": 0.154,
    "normal-slidertick": 0.0565,
    "soft-slidertick": 0.0305,
    "drum-slidertick": 0.0827,
    "normal-sliderslide": 0.0798,
    "soft-sliderslide": 0.0571,
    "drum-sliderslide": 0.0806,
    "normal-sliderwhistle": 0.1264,
    "soft-sliderwhistle": 0.037,
    "drum-sliderwhistle": 0.1264,
    "combobreak": 0.1609,
    "spinnerspin": 0.1242,
    "spinnerbonus": 0.1094,
    "sectionpass": 0.2284,
    "sectionfail": 0.2321,
    "failsound": 0.3512,
    "applause": 0.1194,
    "count": 0.1168,
    "nightcore-kick": 0.2494,
    "nightcore-clap": 0.1034,
    "nightcore-hat": 0.1009,
    "nightcore-finish": 0.1444,
    "click-short": 0.0411,
    "click-short-confirm": 0.051,
    "menuclick": 0.0367,
    "menuback": 0.0752,
}


def put(name, y, loop=False, gain=1.0):
    y = y if y.ndim > 1 else wide(y)
    if not loop:
        y = np.stack([band(y[:, c], 35) for c in (0, 1)], 1)
        k = min(len(y) // 4, 900)
        y[-k:] *= np.linspace(1, 0, k)[:, None]
    y = y * (LEVELS[name] * gain / max(loudness(y), 1e-6))
    peak = abs(y).max()
    if peak > .95:
        y = np.tanh(y / peak * 1.25) / np.tanh(1.25) * .95
    with wave.open(os.path.join(OUT, f"{name}.wav"), "wb") as f:
        f.setnchannels(2)
        f.setsampwidth(2)
        f.setframerate(R)
        f.writeframes((np.clip(y, -1, 1) * 32767).astype("<i2").tobytes())


def loop(d, make):
    """A loop without a seam: the end runs into the beginning."""
    fade = int(.05 * R)
    y = make(d + .05)
    n = int(d * R)
    ramp = np.linspace(0, 1, fade)
    y[:fade] = y[:fade] * np.sqrt(ramp) + y[n:n + fade] * np.sqrt(1 - ramp)
    return y[:n]


# --- Hits. The body is one: a knock with a hair of a snap; the additions lie over it.
def knock(f0, f1, decay, snap, lo=2200, hi=9500, d=.16):
    return mix(d, (0, 1, tone(d, f0, f1, .006) * env(d, decay, .0004)), (0, snap, click(.04, lo, hi, .0045)), (0, .35, tone(d, f0 * 2.7, f1 * 2.6, .004) * env(d, decay * .35, .0003)))


put("normal-hitnormal", wide(knock(620, 235, .030, .85), .10, .10))
put("soft-hitnormal", wide(knock(430, 190, .034, .32, 1200, 5200), .10, .10))
put("drum-hitnormal", wide(mix(.24, (0, 1, tone(.24, 260, 82, .016) * env(.24, .07, .0005)), (0, .5, click(.04, 1500, 7000, .005))), .10, .08))

clap = lambda lo, hi, dec: mix(.26, *[(at, g, band(noise(.2), lo, hi) * env(.2, d, .0004)) for at, g, d in ((0, .75, .006), (.009, .7, .006), (.018, 1, dec))], (0, .45, tone(.2, 330, 180, .01) * env(.2, .03)))
put("normal-hitclap", wide(clap(1100, 9000, .040), .16, .22))
put("soft-hitclap", wide(clap(1500, 6500, .030), .14, .18))
put("drum-hitclap", wide(mix(.3, (0, 1, clap(700, 7500, .060)), (0, .8, tone(.3, 240, 150, .012) * env(.3, .06))), .18, .22))

put("normal-hitfinish", wide(mix(1.5, (0, 1, cymbal(1.5, .34)), (0, .8, tone(.3, 180, 62, .02) * env(.3, .09)), (0, .35, click())), .30, .15))
put("soft-hitfinish", wide(mix(1.7, (0, 1, cymbal(1.7, .42, 5200)), (0, .5, tone(.3, 150, 70, .02) * env(.3, .08)), (0, .14, bell(1.2, 1318, .35))), .35, .2))
put("drum-hitfinish", wide(mix(1.0, (0, .8, cymbal(1.0, .20, 3000)), (0, 1.1, tone(.5, 190, 50, .03) * env(.5, .15))), .25, .12))

put("normal-hitwhistle", wide(mix(.6, (0, 1, bell(.6, 1568, .13)), (0, .4, bell(.5, 2349, .10))), .25, .25))
put("soft-hitwhistle", wide(mix(.7, (0, 1, bell(.7, 1175, .16)), (0, .35, bell(.5, 1760, .12))), .3, .3))
put("drum-hitwhistle", wide(bell(.45, 784, .10, ((1, 1), (1.51, .6), (2.7, .3))), .2, .2))

put("normal-slidertick", wide(mix(.06, (0, 1, tone(.06, 2100, 1500, .004) * env(.06, .008)), (0, .4, click(.02))), .06, .1))
put("soft-slidertick", wide(tone(.07, 1500, 1100, .005) * env(.07, .010), .07, .12))
put("drum-slidertick", wide(tone(.09, 620, 380, .008) * env(.09, .016), .06, .1))

slide = lambda lo, hi, f: loop(1.0, lambda d: band(noise(d), lo, hi, 1) * (1 + .18 * np.sin(2 * np.pi * 9 * t(d))) + .05 * tone(d, f))
put("normal-sliderslide", wide(slide(700, 2600, 330)), loop=True, gain=.7)
put("soft-sliderslide", wide(slide(450, 1700, 247)), loop=True, gain=.7)
put("drum-sliderslide", wide(slide(250, 1100, 165)), loop=True, gain=.7)
sing = lambda f: loop(1.0, lambda d: sum(g * tone(d, round(f * r)) for r, g in ((1, .5), (2, .3), (3, .12))) * (1 + .25 * np.sin(2 * np.pi * 6 * t(d))) + .15 * band(noise(d), 3000, 8000))
put("normal-sliderwhistle", wide(sing(784)), loop=True, gain=.7)
put("soft-sliderwhistle", wide(sing(587)), loop=True, gain=.7)
put("drum-sliderwhistle", wide(sing(392)), loop=True, gain=.7)

# --- The play's events.
saw = lambda d, f: sum(2 * ((f * (1 + k * .004) * t(d) + p) % 1) - 1 for k, p in zip(range(-3, 4), rng.uniform(0, 1, 7))) / 7


def chord(d, notes, decay, cut=3500, attack=.01):
    return band(sum(saw(d, f) for f in notes) / len(notes), 90, cut) * env(d, decay, attack)


# Glass that breaks and falls.
shatter = sum(np.roll(np.pad(bell(.35, f, .05), (0, int(.35 * R))), int(at * R)) * g for f, at, g in zip(rng.uniform(1900, 5200, 14), np.sort(rng.uniform(0, .16, 14)), np.linspace(1, .4, 14)))
put("combobreak", wide(mix(.9, (0, .9, shatter), (0, 1.2, tone(.7, 420, 70, .09) * env(.7, .2)), (0, .8, click(.05, 900, 9000, .012))), .3, .25))
put("spinnerspin", wide(loop(.5, lambda d: band(noise(d), 300, 1500, 1) * (1 + .5 * np.sin(2 * np.pi * 8 * t(d))) + .12 * tone(d, 220))), loop=True, gain=.8)
put("spinnerbonus", wide(mix(1.1, (0, 1, bell(1.1, 1047, .22)), (.05, .9, bell(1.0, 1568, .25)), (.10, .7, bell(1.0, 2093, .25))), .35, .3))
put("sectionpass", wide(mix(1.3, *[(i * .07, 1, chord(1.0, (f, f * 2), .28)) for i, f in enumerate((262, 330, 392, 523))]), .4, .3))
put("sectionfail", wide(mix(1.3, *[(i * .11, 1, chord(1.0, (f, f * 1.5), .3, 1800)) for i, f in enumerate((311, 262, 208))]), .4, .3))
down = 2 ** (-t(2.4) * 1.1)
fall = band(np.sign(np.sin(2 * np.pi * np.cumsum(196 * down) / R)) * .5 + np.sin(2 * np.pi * np.cumsum(98 * down) / R), 40, 1400) * env(2.4, .8, .01)
put("failsound", wide(mix(2.6, (0, 1, fall), (0, .7, shatter), (0, 1, tone(1.0, 120, 38, .08) * env(1.0, .35))), .5, .3))
notes = (262, 392, 523, 659, 784)
swell = mix(5.5, *[(i * .09, .8, chord(5.0, (f, f * 1.005), 1.5, 4200, .03)) for i, f in enumerate(notes)], *[(.5 + i * .11, .35, bell(2.0, f * 4, .5)) for i, f in enumerate((262, 330, 392, 523, 659, 784))], (0, .5, cymbal(3.0, .9)), (0, 1, tone(1.0, 140, 44, .05) * env(1.0, .3)))
put("applause", wide(swell, .9, .35))
put("count", wide(mix(.16, (0, 1, tone(.16, 1175) * env(.16, .035)), (0, .3, click(.02))), .08, .12))

# --- Nightcore's beat.
put("nightcore-kick", wide(mix(.4, (0, 1, tone(.4, 190, 47, .022) * env(.4, .12)), (0, .3, click(.02, 1500, 7000, .003)))))
put("nightcore-clap", wide(clap(1000, 9500, .055), .2, .25))
put("nightcore-hat", wide(cymbal(.12, .022, 7000)))
put("nightcore-finish", wide(cymbal(1.6, .45), .3, .2))

# --- The menus of a skin that brings its own.
put("click-short", wide(knock(900, 520, .012, .6, d=.08), .06, .1))
put("click-short-confirm", wide(mix(.4, (0, 1, knock(900, 520, .012, .6, d=.08)), (.03, .5, bell(.35, 1047, .07))), .15, .2))
put("menuclick", wide(knock(700, 380, .018, .5, d=.1), .08, .12))
put("menuback", wide(mix(.3, (0, 1, tone(.3, 620, 260, .05) * env(.3, .05)), (0, .3, click())), .12, .15))
print(OUT)
