#!/bin/sh
# Makes macshell the login screen. Run as root, after `cargo build --release`.
# Undo: copy the backup it names back to /etc/greetd/config.toml.
set -eu
here=$(dirname "$(readlink -f "$0")")
bin=${1:-$here/../target/release/macshell}
[ "$(id -u)" = 0 ] || { echo "run it with sudo" >&2; exit 1; }
[ -x "$bin" ] || { echo "$bin is missing: cargo build --release" >&2; exit 1; }
id greeter >/dev/null
niri validate -c "$here/niri.kdl"

# Written next to it and renamed: the old one may be running.
install -m 755 "$bin" /usr/local/bin/.macshell.new
mv /usr/local/bin/.macshell.new /usr/local/bin/macshell
# The desktop leaves its wallpaper here, so its user must be in the group greeter.
install -d -o greeter -g greeter -m 2770 /var/cache/macshell-greeter
install -m 644 "$here/niri.kdl" /etc/greetd/macshell-niri.kdl
if [ -e /etc/greetd/config.toml ]; then
    old=/etc/greetd/config.toml.before-macshell-$(date +%Y%m%d-%H%M%S)
    cp -p /etc/greetd/config.toml "$old"
    echo "the old configuration is in $old"
fi
install -m 644 "$here/config.toml" /etc/greetd/config.toml
user=${SUDO_USER:-}
if [ -n "$user" ] && ! id -nG "$user" | grep -qw greeter; then
    echo "for your wallpaper on the login screen: usermod -aG greeter $user, then log in again"
fi
echo "done; it shows after the next logout or restart"
