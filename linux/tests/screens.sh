#!/bin/sh
# Goes through the screens of the Linux app with the keyboard and a screen
# reader, in a room of its own (see room.sh): no window shows on the desktop
# that it is started from, nothing is heard, and an Orca that runs there is
# left alone.
#
#   linux/tests/screens.sh [--network]
#
# Needs mutter, at-spi2-core, dbus, Orca, python-gobject and curl. With
# --network it also exchanges files with a peer, over the internet.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
cd "$here/../.."
cargo build -p dodavo-linux
for argument in "$@"; do
    if [ "$argument" = "--network" ]; then
        cargo build --example peer
    fi
done
exec "$here/room.sh" python3 "$here/orca/screens.py" "$@"
