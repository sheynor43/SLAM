#!/usr/bin/env python3
"""Takes the pictures of the welcome window's guide (ADR-0269) from the real game: a profile
of its own with made up beatmaps, walked through by `SLAM_TOUR_SCRIPT=guide` in each language.
Needs ffmpeg, ImageMagick and a release build of slam. On Windows the capture uses
a hidden OpenGL window. On Linux use a 1920x1080 screen and Mesa EGL.

scripts/guide-pictures.py [--language zh-CN] [--keep]  ->  assets/guide/<language>/<screen>.jpg"""
import argparse
import json
import math
import os
import random
import shutil
import subprocess
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LANGUAGES = ["en", "ru", "zh-CN"]
SCREENS = ["menu", "songs", "game", "options", "skins", "pins", "builder", "hud", "presets", "sounds"]
# Those the guide comes closer to; they are kept in full size as well.
CLOSE = ["menu", "songs", "game", "options", "skins"]
# Artist, title, mapper, tempo, the background's two colours.
SONGS = [
    ("Paper Lanterns", "Slow Tide", "marrow", 92, "#1b2a4a", "#4f86b8"),
    ("Neon Orchard", "Glass Rain", "tessel", 128, "#2a0f45", "#e0569b"),
    ("Kite Season", "Northern Window", "ovoid", 145, "#0d2f2c", "#5ad6a0"),
    ("Hollow Clock", "Second Sunrise", "tessel", 174, "#3a1420", "#ff9a5c"),
    ("Violet Static", "Afterimage", "marrow", 186, "#150b2e", "#8b5cf6"),
    ("Low Orbit", "Satellite Garden", "ovoid", 200, "#101a33", "#5cb8ff"),
]
LEVELS = [("Easy", 3, 2.5, 5, 3), ("Hard", 4, 5, 8, 5), ("Insane", 4, 7.5, 9.2, 6)]


def beatmap(song, level, rng):
    artist, title, mapper, bpm, *_ = song
    name, cs, od, ar, hp = level
    beat = 60000 / bpm
    step = {"Easy": 2, "Hard": 1, "Insane": 0.5}[name]
    objects, x, y, angle, time, count = [], 256.0, 192.0, rng.random() * 6, 1200.0, 0
    while time < 58000:
        angle += rng.uniform(-0.9, 0.9)
        reach = rng.uniform(60, 130) * (1 if name != "Insane" else 1.15)
        x, y = x + reach * math.cos(angle), y + reach * math.sin(angle) * 0.7
        if not (60 < x < 452 and 50 < y < 334):
            angle = math.atan2(192 - y, 256 - x)
            x, y = min(max(x, 60), 452), min(max(y, 50), 334)
        combo = 4 if count % 6 == 0 else 0
        if count % 4 == 3:
            ex, ey = min(max(x + 110 * math.cos(angle), 30), 482), min(max(y + 70 * math.sin(angle), 30), 354)
            length = max(40.0, math.hypot(ex - x, ey - y))
            objects.append(f"{x:.0f},{y:.0f},{time:.0f},{2 + combo},0,L|{ex:.0f}:{ey:.0f},1,{length:.1f}")
            time += max(step, 1) * beat
        else:
            objects.append(f"{x:.0f},{y:.0f},{time:.0f},{1 + combo},0,0:0:0:0:")
        time += step * beat
        count += 1
    return f"""osu file format v14

[General]
AudioFilename: audio.ogg
PreviewTime: 0
Mode: 0

[Metadata]
Title:{title}
Artist:{artist}
Creator:{mapper}
Version:{name}

[Difficulty]
HPDrainRate:{hp}
CircleSize:{cs}
OverallDifficulty:{od}
ApproachRate:{ar}
SliderMultiplier:1.6
SliderTickRate:1

[Events]
0,0,"bg.jpg",0,0

[TimingPoints]
0,{beat:.4f},4,2,0,60,1,0

[HitObjects]
""" + "\n".join(objects) + "\n"


def library(folder):
    rng = random.Random(7)
    for i, song in enumerate(SONGS):
        place = os.path.join(folder, "Songs", f"{i + 1} {song[0]} - {song[1]}")
        os.makedirs(place)
        for level in LEVELS:
            name = f"{song[0]} - {song[1]} ({song[2]}) [{level[0]}].osu"
            with open(os.path.join(place, name), "w") as file:
                file.write(beatmap(song, level, rng))
        subprocess.run(
            ["magick", "-size", "1920x1080", f"gradient:{song[5]}-{song[4]}", "-distort", "SRT", "1.7,25",
             "(", "-size", "1920x1080", "xc:black", "-fill", "white",
             *sum((["-draw", f"circle {x},{y} {x + r},{y}"] for x, y, r in
                   ((rng.randrange(1920), rng.randrange(1080), rng.randrange(60, 420)) for _ in range(9))), []),
             "-blur", "0x24", "-evaluate", "multiply", "0.16", ")", "-compose", "screen", "-composite",
             "-quality", "88", os.path.join(place, "bg.jpg")], check=True)
        subprocess.run(
            ["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i", "anullsrc=r=44100:cl=stereo", "-t", "62",
             "-c:a", "libvorbis", os.path.join(place, "audio.ogg")], check=True)


def settings(language, work):
    window = ('mode = "windowed"\nwindowed_size = "1920x1080"'
              if os.name == "nt" else 'mode = "fullscreen"\nfullscreen_size = "1920x1080"')
    return f"""version = 3
[general]
language = "{language}"
intro = false
welcome_seen = true
legal_accepted = 1
discord_presence = false
file_associations_offered = true
[window]
{window}
[audio]
menu_sounds_volume = 0.0
[updates]
check = false
[paths]
songs = {json.dumps(os.path.join(work, "Songs"), ensure_ascii=False)}
"""


def size_of(path):
    return subprocess.run(["magick", "identify", "-format", "%wx%h", path],
                          capture_output=True, text=True, check=True).stdout


def capture(language, work):
    base = os.path.join(work, language)
    os.makedirs(base)
    env = dict(os.environ, XDG_CONFIG_HOME=f"{base}/config", XDG_DATA_HOME=f"{base}/data",
               SLAM_TOUR_SCRIPT="guide")
    slam = os.path.join(ROOT, "target", "release", "slam")
    if os.name == "nt":
        # The running game and the generator must never share a profile or a log.
        env.update(APPDATA=f"{base}/roaming", LOCALAPPDATA=f"{base}/local")
        slam = shutil.copyfile(slam + ".exe", os.path.join(base, "slam.exe"))
        open(os.path.join(base, "portable"), "w").close()
        config = base
    else:
        config = os.path.join(base, "config", "slam")
        os.makedirs(config)
    with open(os.path.join(config, "slam.toml"), "w", encoding="utf-8") as file:
        file.write(settings(language, work))

    # A tiling window manager may give the window another size at first.
    for attempt in range(4):
        out = os.path.join(base, f"out-{attempt}")
        env["SLAM_TOUR"] = out
        with open(f"{base}/log", "w") as log:
            subprocess.run([slam], env=env, stdout=log, stderr=log, timeout=60, check=True)
        if all(size_of(f"{out}/{screen}.png") == "1920x1080" for screen in SCREENS if screen != "game"):
            break
    else:
        raise RuntimeError(f"{language}: expected 1920x1080 captures in {out}")

    # Practice is drawn separately so that the controls are available.
    folder = f"{work}/Songs/5 Violet Static - Afterimage"
    subprocess.run([slam, "screenshot", f"{folder}/Violet Static - Afterimage (marrow) [Hard].osu",
                    "--time", "21400", "--practice", "--size", "1920x1080", "--dim", "60",
                    "--language", language, "--any-renderer",
                    "--out", f"{base}/game"], env=env, stdout=subprocess.DEVNULL, check=True)
    shot, = os.listdir(f"{base}/game")
    if size_of(f"{base}/game/{shot}") != "1920x1080":
        raise RuntimeError(f"{language}: wrong practice capture size")
    shutil.move(f"{base}/game/{shot}", f"{out}/game.png")
    place = os.path.join(ROOT, "assets", "guide", language)
    os.makedirs(place, exist_ok=True)
    for screen in SCREENS:
        sizes = [("", "960x540")] + [("-close", "1920x1080")] * (screen in CLOSE)
        for ending, size in sizes:
            subprocess.run(["magick", f"{out}/{screen}.png", "-filter", "Lanczos", "-resize", size,
                            "-quality", "90", "-sampling-factor", "4:4:4",
                            f"{place}/{screen}{ending}.jpg"], check=True)
        print(f"{place}/{screen}.jpg")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--language", choices=LANGUAGES, help="generate only this language")
    parser.add_argument("--keep", action="store_true", help="keep the profile and original captures")
    args = parser.parse_args()
    work = tempfile.mkdtemp(prefix="slam-guide-")
    print(work, flush=True)
    os.makedirs(os.path.join(work, "Skins"))
    library(work)
    for language in [args.language] if args.language else LANGUAGES:
        capture(language, work)
    if not args.keep:
        shutil.rmtree(work)


if __name__ == "__main__":
    main()
