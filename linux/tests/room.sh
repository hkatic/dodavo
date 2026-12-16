#!/bin/bash
# Runs a command in a room of its own: a session with its own D-Bus, its own
# Wayland compositor without a screen, its own accessibility bus, settings,
# home folder and no sound. Nothing in it reaches the desktop it is started
# from: no window shows there, nothing is heard, and a screen reader that runs
# there is left alone.
#
#   linux/tests/room.sh <command> [arguments]
#
# Needs mutter, at-spi2-core and dbus. The command finds the room's folder in
# $DODAVO_ROOM (logs go there); it is deleted at the end unless
# DODAVO_KEEP_ROOM=1.
set -u

if [ "${1:-}" != "--inside" ]; then
    ROOM="$(mktemp -d "${TMPDIR:-/tmp}/dodavo-room.XXXXXX")"
    export DODAVO_ROOM="$ROOM"
    export XDG_RUNTIME_DIR="$ROOM/runtime"
    mkdir -m 700 -p "$XDG_RUNTIME_DIR"
    export HOME="$ROOM/home"
    mkdir -p "$HOME"
    export XDG_CONFIG_HOME="$HOME/.config" XDG_DATA_HOME="$HOME/.local/share"
    export XDG_CACHE_HOME="$HOME/.cache" XDG_STATE_HOME="$HOME/.local/state"
    # Settings in memory, so that none of the user's are read or written.
    export GSETTINGS_BACKEND=memory
    unset WAYLAND_DISPLAY DISPLAY DBUS_SESSION_BUS_ADDRESS AT_SPI_BUS_ADDRESS
    unset XAUTHORITY SESSION_MANAGER PULSE_SERVER PIPEWIRE_REMOTE
    export XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=GNOME
    # No sound: the sound servers' sockets are not in this runtime folder, and
    # ALSA's default device is one that plays nothing.
    printf 'pcm.!default { type null }\nctl.!default { type null }\n' > "$ROOM/asound.conf"
    export ALSA_CONFIG_PATH="$ROOM/asound.conf"
    export DODAVO_SILENT=1
    dbus-run-session -- "$0" --inside "$@"
    code=$?
    # Services that the session bus started for what ran there (a file
    # dialog's helpers, say) outlive it. Whatever still carries this room's
    # folder in its environment was started in the room, and only that is
    # stopped.
    for pid in $(pgrep -u "$(id -u)"); do
        if { tr '\0' '\n' < "/proc/$pid/environ"; } 2>/dev/null | grep -qxF "DODAVO_ROOM=$ROOM"; then
            kill "$pid" 2>/dev/null
        fi
    done
    if [ "${DODAVO_KEEP_ROOM:-}" = 1 ]; then
        echo "room: $ROOM" >&2
    else
        # What ran there may still be writing as it ends.
        rm -rf "$ROOM" 2>/dev/null || { sleep 2; rm -rf "$ROOM"; }
    fi
    exit $code
fi
shift

started=()
stop() { for pid in "${started[@]}"; do kill "$pid" 2>/dev/null; done; }
trap stop EXIT

mutter --headless --wayland --no-x11 --virtual-monitor 1280x800 \
    --wayland-display wayland-room > "$DODAVO_ROOM/mutter.log" 2>&1 &
started+=($!)
for _ in $(seq 100); do
    [ -S "$XDG_RUNTIME_DIR/wayland-room" ] && break
    sleep 0.1
done
[ -S "$XDG_RUNTIME_DIR/wayland-room" ] || { echo "room: the compositor did not start" >&2; exit 1; }
export WAYLAND_DISPLAY=wayland-room GDK_BACKEND=wayland

gsettings set org.gnome.desktop.interface toolkit-accessibility true 2>/dev/null
gsettings set org.gnome.desktop.a11y.applications screen-reader-enabled true 2>/dev/null
# Starts the accessibility bus. Without systemd nothing starts its registry.
gdbus call --session --dest org.a11y.Bus --object-path /org/a11y/bus \
    --method org.a11y.Bus.GetAddress > "$DODAVO_ROOM/a11y-address" 2>&1
registry=/usr/lib/at-spi2-registryd
[ -x "$registry" ] || registry=/usr/libexec/at-spi2-registryd
"$registry" > "$DODAVO_ROOM/registryd.log" 2>&1 &
started+=($!)
sleep 0.5

"$@"
