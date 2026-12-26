#!/usr/bin/env bash
# macshell installer: builds the shell and sets it up for your niri session.
#
#   ./install.sh               install, or update an installed copy
#   ./install.sh --greeter     also make macshell the login screen (asks for sudo)
#   ./install.sh --uninstall   remove the program and its service; keeps your settings
#   ./install.sh --yes         answer yes to every question (for scripts)
#   ./install.sh --no-start    install, but do not start macshell or enable it at login
#   ./install.sh --dry-run     show what would happen, change nothing
#   ./install.sh --help
set -Eeuo pipefail

cd "$(dirname "$(readlink -f "$0")")"

BIN=/usr/local/bin/macshell
DATA=${XDG_DATA_HOME:-$HOME/.local/share}/macshell
NIRI_DIR=$HOME/.config/niri/macshell
UNIT_DIR=${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user
LAUNCHER=${XDG_DATA_HOME:-$HOME/.local/share}/applications/macshell-installer.desktop

MODE=install GREETER=0 YES=0 DRY=0 NO_START=0

if [ -t 1 ]; then
    B=$'\e[1m' G=$'\e[32m' Y=$'\e[33m' R=$'\e[31m' C=$'\e[36m' N=$'\e[0m'
else
    B= G= Y= R= C= N=
fi

step() { printf '\n%s==>%s %s%s%s\n' "$C" "$N" "$B" "$*" "$N"; }
ok()   { printf '  %s✓%s %s\n' "$G" "$N" "$*"; }
warn() { printf '  %s!%s %s\n' "$Y" "$N" "$*" >&2; }
die()  { printf '  %s✗%s %s\n' "$R" "$N" "$*" >&2; exit 1; }
trap 'die "stopped at line $LINENO; read the message above, fix it and run the installer again"' ERR

usage() {
    cat <<'EOF'
macshell installer

  ./install.sh               install, or update an installed copy
  ./install.sh --greeter     also make macshell the login screen (asks for sudo)
  ./install.sh --uninstall   remove the program and its service; keeps your settings
  ./install.sh --yes         answer yes to every question (for scripts)
  ./install.sh --no-start    install, but do not start macshell or enable it at login
  ./install.sh --dry-run     show what would happen, change nothing
  ./install.sh --help        this text
EOF
}

# Uses the graphical password prompt when the GUI installer sets SUDO_ASKPASS.
sudo() { command sudo ${SUDO_ASKPASS:+-A} "$@"; }

# Answers a yes/no question. --yes says yes to all; with no terminal, takes the default.
ask() {
    local hint reply
    if [ "$2" = y ]; then hint="[Y/n]"; else hint="[y/N]"; fi
    if [ "$YES" = 1 ]; then return 0; fi
    if [ ! -t 0 ]; then [ "$2" = y ]; return; fi
    read -r -p "  $1 $hint " reply || reply=
    reply=${reply:-$2}
    [[ $reply =~ ^[yY] ]]
}

# Runs a command, or only prints it with --dry-run.
run() {
    if [ "$DRY" = 1 ]; then
        printf '  (dry run) %s\n' "$*"
    else
        "$@"
    fi
}

while [ $# -gt 0 ]; do
    case $1 in
        --greeter) GREETER=1 ;;
        --uninstall) MODE=uninstall ;;
        -y|--yes) YES=1 ;;
        --dry-run) DRY=1 ;;
        --no-start) NO_START=1 ;;
        -h|--help) usage; exit 0 ;;
        *) die "unknown option: $1 (see --help)" ;;
    esac
    shift
done

check_system() {
    step "Checking your system"
    [ "$(id -u)" -ne 0 ] || die "run this as your normal user; it asks for sudo when it needs it"
    command -v systemctl >/dev/null || die "systemctl not found: macshell runs as a systemd user service"
    if ! command -v cargo >/dev/null; then
        die "Rust is not installed. Get it from https://rustup.rs and run the installer again"
    fi
    local v
    v=$(cargo --version | awk '{print $2}')
    if [ "$(printf '1.85.0\n%s\n' "$v" | sort -V | head -n 1)" != 1.85.0 ]; then
        die "Rust 1.85 or newer is needed, you have $v. Update with: rustup update"
    fi
    ok "Rust $v"
    if command -v niri >/dev/null; then ok "niri found"; else warn "niri not found: macshell is made for the niri window manager"; fi
    if command -v jq >/dev/null; then ok "jq found"; else warn "jq not found: the AI usage widgets need it, install it with your package manager"; fi
    if [ "$DRY" = 0 ] && ! command -v sudo >/dev/null; then die "sudo not found"; fi
    if ! systemctl --user show-environment >/dev/null 2>&1; then
        warn "no systemd user session here: the service is installed but cannot start until you log in to niri"
    fi
}

show_plan() {
    printf '\n%sThis will:%s\n' "$B" "$N"
    echo "  1. build macshell in release mode (a few minutes the first time)"
    echo "  2. install the program to $BIN (needs sudo)"
    echo "  3. copy the AI usage providers to $DATA"
    echo "  4. install the niri settings to $NIRI_DIR (your existing files are kept)"
    echo "  5. install the systemd user service to $UNIT_DIR"
    if [ "$GREETER" = 1 ]; then
        echo "  6. make macshell the login screen through greetd (needs sudo)"
    fi
    echo
}

build() {
    step "Building macshell"
    run cargo build --release
    if [ "$DRY" = 0 ] && [ ! -x target/release/macshell ]; then
        die "the build finished but target/release/macshell is missing"
    fi
    ok "built target/release/macshell"
}

install_program() {
    step "Installing the program"
    if [ "$GREETER" = 1 ]; then
        # The greeter script installs the same binary, and sets up the login screen too.
        run sudo ./greeter/install.sh "$PWD/target/release/macshell"
        ok "login screen set up"
    else
        # Written next to the target and renamed: the old binary may be running.
        run sudo install -m 755 target/release/macshell "$BIN.new"
        run sudo mv "$BIN.new" "$BIN"
        ok "installed $BIN"
    fi
}

install_files() {
    step "Setting up your files"
    run mkdir -p "$DATA" "$NIRI_DIR" "$UNIT_DIR"
    run rm -rf "$DATA/providers"
    run cp -r providers "$DATA/"
    ok "AI usage providers in $DATA/providers"

    # Your niri files are yours once they exist: a changed file is never overwritten.
    local f
    for f in desktop effects keys; do
        if [ -e "$NIRI_DIR/$f.kdl" ]; then
            ok "kept your $NIRI_DIR/$f.kdl"
        else
            run install -m 644 "niri/$f.kdl" "$NIRI_DIR/"
            ok "installed $f.kdl"
        fi
    done

    # Fixes for files installed by older versions.
    if [ -e "$NIRI_DIR/desktop.kdl" ]; then
        run sed -zi 's/window-rule {\n    match app-id="^macshell\$"\n    open-floating true\n}\n//' "$NIRI_DIR/desktop.kdl"
    fi
    if [ -e "$NIRI_DIR/keys.kdl" ]; then
        run sed -i 's/^\( *Mod+P .*title="\)Displays\(" { spawn "[^"]*"\) "settings" "open" "display"/\1Display Mode\2 "display" "project"/' "$NIRI_DIR/keys.kdl"
    fi

    run install -m 644 niri/macshell.service "$UNIT_DIR/"
    run systemctl --user daemon-reload
    ok "service installed"
    install_launcher
}

# An app menu entry that opens the graphical installer, for updates and removal.
install_launcher() {
    if [ "$DRY" = 1 ]; then
        echo "  (dry run) write $LAUNCHER"
        return
    fi
    mkdir -p "$(dirname "$LAUNCHER")"
    cat > "$LAUNCHER" <<EOF
[Desktop Entry]
Type=Application
Name=macshell Installer
Comment=Install, update or remove macshell
Exec="$PWD/gui/install-gui.sh"
Icon=$PWD/assets/macshell-logo.svg
Terminal=false
Categories=Settings;System;
EOF
    if command -v update-desktop-database >/dev/null; then
        update-desktop-database "$(dirname "$LAUNCHER")" 2>/dev/null || true
    fi
    ok "installer added to your app menu"
}

finish() {
    step "Done"
    ok "macshell is installed"
    local default=n
    # Only offer a start when this is a niri session, where the shell can show up right away.
    if [ -n "${NIRI_SOCKET:-}" ]; then default=y; fi
    if [ "$NO_START" = 1 ]; then
        echo "  Start it later with:  systemctl --user enable --now macshell"
    elif ask "Start macshell now and at every login?" "$default"; then
        run systemctl --user enable macshell
        run systemctl --user restart macshell
        ok "macshell started"
    else
        echo "  Start it later with:  systemctl --user enable --now macshell"
    fi
    cat <<EOF

  ${B}Next steps${N}
    Shortcuts:  Mod+Shift+/ shows them all   (Mod+Space: Spotlight, Mod+Comma: Settings)
    Settings:   Mod+Comma, or click the logo in the menu bar
    Update:     git pull, then ./install.sh
    Remove:     ./install.sh --uninstall
EOF
}

install_mode() {
    printf '%smacshell installer%s\n' "$B" "$N"
    check_system
    show_plan
    if ! ask "Continue?" y; then
        echo "Cancelled. Nothing was changed."
        exit 0
    fi
    # Ask for the password now, not after a long build.
    if [ "$DRY" = 0 ]; then sudo -v; fi
    build
    install_program
    install_files
    finish
}

uninstall_mode() {
    step "Removing macshell"
    echo "  This removes the program, the service and the AI usage providers."
    echo "  Your settings in $NIRI_DIR stay."
    if ! ask "Remove macshell?" n; then
        echo "Cancelled. Nothing was changed."
        exit 0
    fi
    if [ "$DRY" = 0 ]; then sudo -v; fi
    run systemctl --user disable --now macshell || true
    run rm -f "$UNIT_DIR/macshell.service"
    run systemctl --user daemon-reload || true
    run sudo rm -f "$BIN"
    run rm -rf "$DATA"
    run rm -f "$LAUNCHER"
    ok "macshell is removed"
    warn "your niri files in $NIRI_DIR still start macshell; remove them if you no longer want it"
    if [ "$GREETER" = 1 ]; then
        warn "the login screen was not changed; see greeter/install.sh for how to undo it"
    fi
}

case $MODE in
    install) install_mode ;;
    uninstall) uninstall_mode ;;
esac
