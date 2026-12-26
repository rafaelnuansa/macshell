#!/bin/sh
# Opens the graphical installer: the GTK 4 window when its libraries are there, else the zenity one.
here=$(dirname "$(readlink -f "$0")")
if python3 -c "import gi; gi.require_version('Gtk', '4.0'); gi.require_version('Adw', '1'); from gi.repository import Adw" >/dev/null 2>&1; then
    exec python3 "$here/installer.py" "$@"
fi
exec "$here/zenity-installer.sh" "$@"
