"""Types keys into the room's compositor through Mutter's remote desktop
interface, as a keyboard would."""

import time

from gi.repository import Gio, GLib

NAMES = {
    "tab": 0xFF09, "enter": 0xFF0D, "esc": 0xFF1B, "space": 0x20, "backspace": 0xFF08,
    "up": 0xFF52, "down": 0xFF54, "left": 0xFF51, "right": 0xFF53,
    "home": 0xFF50, "end": 0xFF57, "pageup": 0xFF55, "pagedown": 0xFF56,
    "delete": 0xFFFF, "menu": 0xFF67, "comma": 0x2C,
}
MODIFIERS = {"alt": 0xFFE9, "ctrl": 0xFFE3, "shift": 0xFFE1}


def keysym(name):
    """The key that `name` stands for: "tab", "f10", or a character."""
    if name in NAMES:
        return NAMES[name]
    if len(name) > 1 and name[0] == "f" and name[1:].isdigit():
        return 0xFFBE + int(name[1:]) - 1
    if len(name) == 1:
        return ord(name)
    raise ValueError(f"no such key: {name}")


class Keyboard:
    def __init__(self):
        self.bus = Gio.bus_get_sync(Gio.BusType.SESSION)
        self.path = self.bus.call_sync(
            "org.gnome.Mutter.RemoteDesktop", "/org/gnome/Mutter/RemoteDesktop",
            "org.gnome.Mutter.RemoteDesktop", "CreateSession", None, None, 0, -1, None,
        ).unpack()[0]
        self._call("Start")

    def _call(self, method, args=None):
        return self.bus.call_sync(
            "org.gnome.Mutter.RemoteDesktop", self.path,
            "org.gnome.Mutter.RemoteDesktop.Session", method, args, None, 0, -1, None,
        )

    def _key(self, sym, down):
        self._call("NotifyKeyboardKeysym", GLib.Variant("(ub)", (sym, down)))

    def tap_shift(self):
        self._key(MODIFIERS["shift"], True)
        self._key(MODIFIERS["shift"], False)

    def press(self, combination):
        """Presses a key, with its modifiers before it: "ctrl+shift+o"."""
        *modifiers, name = combination.split("+") if combination != "+" else ["+"]
        held = [MODIFIERS[m] for m in modifiers]
        # With a moment between the keys, as fingers leave: a program that
        # gets Alt, a letter and both releases at once opens a menu with the
        # last of them, a release, which the desktop refuses.
        for sym in held:
            self._key(sym, True)
            time.sleep(0.04)
        self._key(keysym(name), True)
        time.sleep(0.04)
        self._key(keysym(name), False)
        for sym in reversed(held):
            time.sleep(0.04)
            self._key(sym, False)
        time.sleep(0.05)

    def type(self, text):
        for character in text:
            upper = character.isupper() or character in '!@#$%^&*()_+{}|:"<>?~'
            if upper:
                self._key(MODIFIERS["shift"], True)
            self._key(ord(character), True)
            self._key(ord(character), False)
            if upper:
                self._key(MODIFIERS["shift"], False)
            time.sleep(0.02)
