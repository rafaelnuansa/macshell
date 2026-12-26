#!/bin/sh
# sudo asks for the password through this script (SUDO_ASKPASS), see installer.py.
exec python3 "$(dirname "$(readlink -f "$0")")/installer.py" --askpass "$@"
