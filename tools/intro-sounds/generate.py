#!/usr/bin/env python3
"""Makes the startup intro's sound and voice (ADR-0256) and the goodbye (ADR-0257) into
assets/intro/*.ogg.

Both files cover the whole intro, so the game starts them together and they stay in step.
The cuts and the impact are built from the parts of the interface sounds
(tools/ui-sounds/generate.py); the voice is espeak-ng's speech, slowed down, ring modulated
and driven. The times below are those of crates/slam-ui/src/intro.rs.

    python3 tools/intro-sounds/generate.py [effects] [voice] [goodbye]

Without names it makes all three. espeak-ng does not always speak alike to the last bit, so
make only the file that changes. Needs numpy, espeak-ng and ffmpeg (libvorbis).
"""
import pathlib, subprocess, sys, tempfile
import numpy as np

ROOT = pathlib.Path(__file__).resolve().parents[2]
CUTS = (.35, .83, 1.31, 1.79)
IMPACT = 2.53
WORDS = ("Stable", "Laser", "Always", "Mythical")
FIT = (.46, .46, .46, .60)  # the longest each word may take

# The synthesizer's parts: everything before the first sound of the interface set.
exec((ROOT / "tools/ui-sounds/generate.py").read_text().split("Q['hover']")[0])


def cut(i, note):
    """A cut: each a step up the menu's chord and a little bigger."""
    g = .8 + .12 * i
    return b.out(mix(.55, (0, g, b.boom(.4, 50, .10 + .02 * i)), (0, .9, b.syn(.45, note, 11000, 380, .05, .10, (1, 1.5, 2))),
                     (0, .8, b.snap(.12, 1500, 10000, .022)), (0, g, b.las(.35, 10500, 120, .03, .08))), .5, .42, .52 + .05 * i)


LEAD = .3  # the impact's sound starts this long before the hit


def impact():
    """Two hits: the desktop gives way, then the logo lands."""
    rise = gate(b.syn(.3, 2, 400, 11000, .15, .5, (1, 1.5, 2)), 28, .5)
    rise = rise * np.linspace(.15, 1, len(rise))[:, None]
    return b.out(mix(2.2, (0, .6, rise[:int(.16 * S)]), (.17, .75, b.boom(.2, 58, .05)), (.17, .8, b.las(.2, 9000, 160, .025, .05)),
                     (LEAD, 1.25, b.boom(1.3, 41, .36)), (LEAD, 1.1, b.syn(1.6, 2, 14000, 400, .14, .36, (1, 1.5, 2, 3))),
                     (LEAD, .9, b.snap(.3, 1300, 10000, .05)), (LEAD, .7, b.air(1.1, 8000, 5500, 280, .04))), 1.2, .55, .84)


def band(x, lo, hi):
    X = np.fft.rfft(x); f = np.fft.rfftfreq(len(x), 1 / R)
    return np.fft.irfft(X / np.sqrt(1 + (lo / (f + 1e-9)) ** 6) / np.sqrt(1 + (f / hi) ** 6), len(x))


def norm(x): return x / (np.abs(x).max() + 1e-9)


def speak(word, speed):
    with tempfile.NamedTemporaryFile(suffix=".wav") as f:
        ssml = f'<speak><prosody range="0%">{word}</prosody></speak>'  # one note, no melody
        subprocess.run(["espeak-ng", "-m", "-v", "en-us+f3", "-p", "25", "-s", str(speed), "-w", f.name, ssml], check=True)
        raw = subprocess.run(["ffmpeg", "-v", "error", "-i", f.name, "-ar", str(R), "-ac", "1", "-f", "f32le", "-"], check=True, capture_output=True).stdout
    x = np.frombuffer(raw, np.float32).astype(float)
    on = np.flatnonzero(np.abs(x) > .02 * np.abs(x).max())
    x = x[on[0]:on[-1] + 480].copy(); x[-480:] *= np.linspace(1, 0, 480)
    return norm(x)


def vocode(x, root):
    """The voice's bands shape a detuned saw."""
    t = np.arange(len(x)) / R
    carrier = sum(2 * ((root * d * t + rng.random()) % 1) - 1 for d in (.992, 1, 1.008)) + .3 * rng.standard_normal(len(x))
    k = np.hanning(int(R * .011)); k /= k.sum(); edges = np.geomspace(110, 10000, 26); y = np.zeros(len(x))
    for lo, hi in zip(edges, edges[1:]):
        c = band(carrier, lo, hi); y += c / (np.sqrt((c ** 2).mean()) + 1e-9) * np.convolve(np.abs(band(x, lo, hi)), k, "same")
    return norm(y)


def titan(word, fit):
    for speed in range(200, 440, 12):
        x = speak(word, speed); x = np.interp(np.arange(0, len(x) - 1, .76), np.arange(len(x)), x)  # lower and slower
        if len(x) / R <= fit: break
    ring_ = x * np.sin(2 * np.pi * 58 * np.arange(len(x)) / R)
    y = np.tanh(4 * norm(.8 * x + .45 * ring_ + .5 * vocode(x, 55)))
    out = np.zeros((len(y) + int(.35 * R), 2)); out[:len(y), 0] = y; out[:len(y), 1] = np.roll(y, 200)
    for d, g in ((.007, .35), (.017, .25), (.031, .18), (.12, .10)):
        k = int(d * R); out[k:] += g * out[:-k, ::-1].copy()
    out[-4800:] *= np.linspace(1, 0, 4800)[:, None]
    out = np.stack([band(out[:, c], 45, 9000) for c in (0, 1)], 1)
    rms = np.sqrt((out[:len(y)] ** 2).mean()); out = np.tanh(out * .32 / rms)
    return out / max(1, np.abs(out).max() / .95)


def track(parts):
    y = np.zeros((int((max(at + len(p) / R for at, _, p in parts) + .01) * R), 2))
    for at, gain, p in parts: i = int(round(at * R)); y[i:i + len(p)] += gain * p
    return y


effects = track([(at, .7, cut(i, note)) for i, (at, note) in enumerate(zip(CUTS, (1, 1.5, 2, 3)))] + [(IMPACT - LEAD, 1.1, impact())])
voice = track([(at, 1.3, titan(w, f)) for at, w, f in zip(CUTS, WORDS, FIT)])
LEVEL = .769  # one for all, so that their balance stays
goodbye = track([(0, 1.3, titan("See you next time", 1.3))])
for name, y in (("effects", effects), ("voice", voice), ("goodbye", goodbye)):
    if sys.argv[1:] and name not in sys.argv[1:]: continue
    pcm = (y * LEVEL * 32767).astype("<i2").tobytes()
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "s16le", "-ar", str(R), "-ac", "2", "-i", "-", "-map_metadata", "-1", "-fflags", "+bitexact",
                    "-flags:a", "+bitexact", "-c:a", "libvorbis", "-q:a", "6", str(ROOT / f"assets/intro/{name}.ogg")], input=pcm, check=True)
    print(f"{name}: {len(y)/R:.2f} s, peak {np.abs(y).max()*LEVEL:.2f}")
