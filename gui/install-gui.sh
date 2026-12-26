#!/usr/bin/env bash
# Graphical installer for macshell: a few dialogs around install.sh.
# Opened from the "macshell Installer" app menu entry, or run it directly.
# Needs zenity.
set -Eeuo pipefail

cd "$(dirname "$(readlink -f "$0")")/.."

TITLE="macshell installer"
LOG=${XDG_CACHE_HOME:-$HOME/.cache}/macshell-install.log

if ! command -v zenity >/dev/null; then
    echo "The graphical installer needs zenity: install it (on Arch: sudo pacman -S zenity)." >&2
    echo "Or run ./install.sh in a terminal instead." >&2
    exit 1
fi

# The install is paused while the password dialog is open; sudo asks through this script.
askpass=$(mktemp)
trap 'rm -f "$askpass"' EXIT
printf '%s\n' '#!/bin/sh' 'exec zenity --password --title="macshell: sudo password" 2>/dev/null' > "$askpass"
chmod 700 "$askpass"
export SUDO_ASKPASS=$askpass

# What to do: install (or update) or remove. Cancel leaves without changes.
action=$(zenity --list --radiolist --title="$TITLE" --width=480 --height=260 \
    --text="What would you like to do?" \
    --column="Pick" --column="id" --column="Action" --hide-column=2 --print-column=2 \
    TRUE install "Install or update macshell" \
    FALSE remove "Remove macshell (your settings stay)") || exit 0

args=(--yes)
if [ "$action" = install ]; then
    options=$(zenity --list --checklist --title="$TITLE" --width=520 --height=280 \
        --text="Choose what to set up:" --separator=" " \
        --column="Pick" --column="id" --column="Option" --hide-column=2 --print-column=2 \
        TRUE autostart "Start macshell now and at every login" \
        FALSE greeter "Make macshell the login screen (needs your password)") || exit 0
    case " $options " in *" autostart "*) ;; *) args+=(--no-start) ;; esac
    case " $options " in *" greeter "*) args+=(--greeter) ;; esac

    details="macshell will be built here and installed for your user.\n\n"
    details+="• The program goes to /usr/local/bin (asks for your password)\n"
    details+="• The AI usage providers, niri settings and service go to your home folder\n"
    details+="• Settings you already have are kept\n"
    if [[ " ${args[*]} " == *" --greeter "* ]]; then
        details+="• macshell becomes the login screen\n"
    fi
    details+="\nThe first build takes a few minutes."
    zenity --question --title="$TITLE" --width=480 --ok-label="Install" --cancel-label="Cancel" \
        --text="$(printf '%b' "$details")" || exit 0
else
    args=(--uninstall --yes)
    zenity --question --title="$TITLE" --width=440 --ok-label="Remove" --cancel-label="Cancel" \
        --text="Remove the macshell program, its service and the app menu entry?\n\nYour settings in ~/.config/niri/macshell stay." \
        || exit 0
fi

mkdir -p "$(dirname "$LOG")"
./install.sh "${args[@]}" </dev/null >"$LOG" 2>&1 &
pid=$!
zenity --progress --pulsate --no-cancel --title="$TITLE" --width=420 \
    --text="Working on macshell. This takes a few minutes the first time..." 2>/dev/null &
progress=$!

status=0
wait "$pid" || status=$?
kill "$progress" 2>/dev/null || true
wait "$progress" 2>/dev/null || true

if [ "$status" -eq 0 ]; then
    if [ "$action" = install ]; then
        msg="macshell is installed. Open Settings with Mod+Comma, or see the keys with Mod+Shift+/."
    else
        msg="macshell is removed."
    fi
    zenity --info --title="$TITLE" --width=420 --text="$msg" 2>/dev/null
else
    zenity --error --title="$TITLE" --width=420 \
        --text="The installation did not finish. The full log is in $LOG. The last lines are shown next." 2>/dev/null || true
    tail -n 40 "$LOG" | zenity --text-info --title="$TITLE: log" --width=720 --height=420 2>/dev/null || true
    exit "$status"
fi
