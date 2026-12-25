#!/bin/sh
# Builds and installs macshell: the desktop for you, and with --greeter the login screen too.
# Asks for sudo. Run it again to update.
set -eu
cd "$(dirname "$(readlink -f "$0")")"
cargo build --release
if [ "${1:-}" = --greeter ]; then
    sudo ./greeter/install.sh "$PWD/target/release/macshell"
else
    sudo install -m 755 target/release/macshell /usr/local/bin/.macshell.new
    sudo mv /usr/local/bin/.macshell.new /usr/local/bin/macshell
fi
data=${XDG_DATA_HOME:-$HOME/.local/share}/macshell
mkdir -p "$data" ~/.config/niri/macshell ~/.config/systemd/user
rm -rf "$data/providers"; cp -r providers "$data/"
for f in desktop effects keys; do
    # Yours once it is there: a changed file is left alone.
    [ -e ~/.config/niri/macshell/$f.kdl ] || install -m 644 niri/$f.kdl ~/.config/niri/macshell/
done
# Settings and Notes used to float; that rule goes from files installed before.
sed -zi 's/window-rule {\n    match app-id="^macshell\$"\n    open-floating true\n}\n//' ~/.config/niri/macshell/desktop.kdl
# Mod+P opened the settings; now it chooses the display mode.
sed -i 's/^\( *Mod+P .*title="\)Displays\(" { spawn "[^"]*"\) "settings" "open" "display"/\1Display Mode\2 "display" "project"/' ~/.config/niri/macshell/keys.kdl
install -m 644 niri/macshell.service ~/.config/systemd/user/
systemctl --user daemon-reload
echo "installed; start or update it with: systemctl --user restart macshell"
