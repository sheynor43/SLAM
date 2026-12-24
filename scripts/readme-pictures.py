#!/usr/bin/env python3
"""Takes the README's pictures from the real game: the made up beatmaps of the guide's
pictures with a break in them, walked through by `SLAM_TOUR_SCRIPT=readme` and `guide` in
each language. Needs what `guide-pictures.py` does.

scripts/readme-pictures.py [WORK]  ->  docs/images/<language>/<screen>.jpg
WORK keeps the full frames; a walk whose frames are there is not taken again."""
import glob
import os
import runpy
import shutil
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
GUIDE = runpy.run_path(os.path.join(ROOT, "scripts", "guide-pictures.py"))
SLAM = f"{ROOT}/target/release/slam"
# The picture's name and the frame it is of.
SCREENS = {
    "menu": "menu", "menu-open": "guide/menu", "song-select": "guide/songs", "mods": "mods",
    "gameplay": "gameplay-2", "break": "break-2", "results": "results", "practice": "practice",
    "settings": "guide/options", "skins": "guide/skins", "skin-builder": "guide/builder",
    "hud": "guide/hud", "welcome": "welcome", "documents": "documents", "look": "look", "guide": "guide",
}
# The break, and where the beatmaps end: a play fits into the walk.
BREAK = (20000, 32000)
END = 42000


def with_break(path):
    head, objects = open(path).read().split("[HitObjects]\n")
    head = head.replace('0,0,"bg.jpg",0,0\n', f'0,0,"bg.jpg",0,0\n2,{BREAK[0]},{BREAK[1]}\n')
    def kept(line):
        time = int(line.split(",")[2])
        return time < BREAK[0] - 1200 or BREAK[1] + 500 < time < END
    with open(path, "w") as file:
        file.write(head + "[HitObjects]\n" + "\n".join(filter(kept, objects.split("\n")[:-1])) + "\n")


def walk(work, language, script, out):
    base = f"{work}/{language}-{script}"
    env = dict(os.environ, XDG_CONFIG_HOME=f"{base}/config", XDG_DATA_HOME=f"{base}/data",
               SLAM_TOUR=out, SLAM_TOUR_SCRIPT=script)
    if os.path.isdir(base):
        return env
    os.makedirs(f"{base}/config/slam")
    with open(f"{base}/config/slam/slam.toml", "w") as file:
        file.write(GUIDE["settings"](language, work) + '[gameplay]\nbreak_display = "slam"\n')
    with open(f"{base}/log", "w") as log:
        subprocess.run([SLAM], env=env, stdout=log, stderr=log, timeout=110, check=True)
    for frame in glob.glob(f"{out}/*.png"):
        size = subprocess.run(["magick", "identify", "-format", "%wx%h", frame],
                              capture_output=True, text=True, check=True).stdout
        if size != "1920x1080":
            sys.exit(f"{frame} is {size}, not 1920x1080: run it again")
    return env


def main():
    work = sys.argv[1] if len(sys.argv) > 1 else tempfile.mkdtemp(prefix="slam-readme-")
    if not os.path.isdir(f"{work}/Songs"):
        GUIDE["library"](work)
        for path in glob.glob(f"{work}/Songs/*/*.osu"):
            with_break(path)
    for language in GUIDE["LANGUAGES"]:
        out = f"{work}/out/{language}"
        walk(work, language, "guide", f"{out}/guide")
        env = walk(work, language, "readme", out)
        folder = f"{work}/Songs/5 Violet Static - Afterimage"
        subprocess.run([SLAM, "screenshot", f"{folder}/Violet Static - Afterimage (marrow) [Hard].osu",
                        "--time", "16400", "--practice", "--size", "1920x1080", "--dim", "60",
                        "--language", language, "--any-renderer", "--out", f"{work}/practice-{language}"],
                       env=env, stdout=subprocess.DEVNULL, check=True)
        shot = glob.glob(f"{work}/practice-{language}/*")[0]
        shutil.move(shot, f"{out}/practice.png")
        place = f"{ROOT}/docs/images/{language}"
        os.makedirs(place, exist_ok=True)
        for name, frame in SCREENS.items():
            subprocess.run(["magick", f"{out}/{frame}.png", "-filter", "Lanczos", "-resize", "1600x",
                            "-quality", "84", f"{place}/{name}.jpg"], check=True)
        print(place)


if __name__ == "__main__":
    main()
