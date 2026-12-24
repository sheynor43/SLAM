#!/bin/sh
# Downloads the SLAM installer for Linux and opens it (ADR-0284):
#   curl -fsSL https://raw.githubusercontent.com/sheynor43/SLAM/main/packaging/linux/install.sh | sh
# Needs curl or wget and nothing else. Asks for no rights and changes nothing by itself: the
# window it opens does, once told to.
set -eu

name="SLAM-Setup-x86_64.AppImage"
releases="${SLAM_RELEASES_URL:-https://api.github.com/repos/sheynor43/SLAM/releases}"

say() { printf '%s\n' "$*" >&2; }
fail() { say "SLAM: $*"; exit 1; }

# Everything is in a function: a download of this script cut short runs nothing.
main() {
    [ "$(uname -s)" = Linux ] || fail "this installer is for Linux."
    case "$(uname -m)" in
        x86_64 | amd64) ;;
        *) fail "only x86-64 computers are supported, this one is $(uname -m)." ;;
    esac
    if [ -z "${WAYLAND_DISPLAY:-}${DISPLAY:-}" ]; then
        fail "no desktop session here: run this in a terminal on the desktop."
    fi

    if command -v curl >/dev/null 2>&1; then
        get() { curl -fsSL "$1"; }
        save() { curl -fL --progress-bar -o "$2" "$1"; }
    elif command -v wget >/dev/null 2>&1; then
        get() { wget -qO- "$1"; }
        save() { wget -O "$2" "$1"; }
    else
        fail "curl or wget is needed."
    fi

    # Not releases/latest: that one leaves out pre-releases, which all are for now.
    list=$(get "$releases") || fail "GitHub does not answer, try again later."
    url=$(printf '%s\n' "$list" | tr ',{}' '\n\n\n' |
        sed -n 's/.*"browser_download_url": *"\([^"]*\)".*/\1/p' |
        grep "/$name\$" | head -n 1) || true
    [ -n "$url" ] || fail "no release has an installer yet."

    dir=$(mktemp -d) || fail "cannot make a temporary folder."
    trap 'rm -rf "$dir"' EXIT
    trap 'exit 1' HUP INT TERM
    say "Downloading $url"
    save "$url" "$dir/$name" || fail "the download failed."
    chmod +x "$dir/$name"

    # An AppImage mounts itself with FUSE; without it, it can unpack itself instead.
    if [ ! -e /dev/fuse ] || ! { command -v fusermount3 || command -v fusermount; } >/dev/null 2>&1; then
        APPIMAGE_EXTRACT_AND_RUN=1
        export APPIMAGE_EXTRACT_AND_RUN
    fi
    "$dir/$name"
}

main "$@"
