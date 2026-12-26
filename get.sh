#!/bin/sh
# macshell online installer. Downloads macshell (or updates it) and starts its installer:
#
#   curl -fsSL https://raw.githubusercontent.com/rafaelnuansa/macshell/main/get.sh | sh
#
# Want to read it first?  curl -fsSLO <the same URL>  then  sh get.sh
# Arguments go to install.sh:  ... | sh -s -- --greeter
# Put macshell somewhere else with MACSHELL_DIR=/some/folder.
set -eu

REPO=${MACSHELL_REPO:-https://github.com/rafaelnuansa/macshell.git}
DIR=${MACSHELL_DIR:-$HOME/.local/src/macshell}

say() { printf '==> %s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

# Piped in from curl, stdin is the script: take the questions from the terminal instead.
if [ ! -t 0 ] && (exec </dev/tty) 2>/dev/null; then
    exec </dev/tty
fi

mkdir -p "$(dirname "$DIR")"
if command -v git >/dev/null 2>&1; then
    if [ -d "$DIR/.git" ]; then
        say "Updating macshell in $DIR"
        git -C "$DIR" pull --ff-only || die "could not update $DIR; fix or remove that folder and run again"
    else
        say "Downloading macshell to $DIR"
        git clone --depth 1 "$REPO" "$DIR" || die "could not download macshell from $REPO"
    fi
elif command -v curl >/dev/null 2>&1 && command -v tar >/dev/null 2>&1; then
    # Without git: the source as a tarball. Updates replace the files and keep the build in target/.
    say "Downloading macshell to $DIR"
    mkdir -p "$DIR"
    curl -fsSL https://codeload.github.com/rafaelnuansa/macshell/tar.gz/refs/heads/main \
        | tar -xz -C "$DIR" --strip-components=1 || die "could not download macshell"
else
    die "git, or curl and tar, is needed to download macshell"
fi

cd "$DIR"
if [ "$#" -eq 0 ] && [ -n "${WAYLAND_DISPLAY:-}${DISPLAY:-}" ] && command -v zenity >/dev/null 2>&1; then
    exec ./gui/install-gui.sh
fi
exec ./install.sh "$@"
