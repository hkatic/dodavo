"""What a test does in the room (see ../room.sh): starts a second Orca that
says nothing aloud and writes down what it would say, starts programs, presses
keys, and reads what Orca said.

The second Orca never carries the process name "orca" and looks for no other
Orca, so one that runs on the desktop is neither seen nor touched."""

import json
import os
import subprocess
import sys
import time

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, Gio, GLib

from keys import Keyboard

HERE = os.path.dirname(os.path.abspath(__file__))
ROOM = os.environ.get("DODAVO_ROOM")
SECRET = "room"


class Room:
    def __init__(self):
        if not ROOM or not os.environ.get("WAYLAND_DISPLAY", "").endswith("-room"):
            sys.exit("Run this through linux/tests/room.sh, never on a desktop.")
        self.bus = Gio.bus_get_sync(Gio.BusType.SESSION)
        self.log = os.path.join(ROOM, "speech.jsonl")
        self.position = 0
        self.started = []
        env = dict(
            os.environ,
            ORCA_TEST_RPC_SECRET=SECRET,
            # Nothing listens there: should Orca reach for a speech server of
            # its own, it finds none.
            SPEECHD_ADDRESS="inet_socket:127.0.0.1:9",
            PYTHONPATH=os.path.join(HERE, "silent"),
        )
        self.notices = os.path.join(ROOM, "notifications.jsonl")
        self.notices_read = 0
        self.start([sys.executable, os.path.join(HERE, "notifications.py")], "notifications")
        # A panel that takes status icons, unless the test is of a desktop
        # that has none.
        if os.environ.get("DODAVO_ROOM_NO_TRAY") != "1":
            self.start([sys.executable, os.path.join(HERE, "tray.py")], "tray")
        self.orca = self.start(
            [sys.executable, os.path.join(HERE, "private_orca.py")], "orca", env=env
        )
        for _ in range(150):
            try:
                self._orca("", "GetVersion", None)
                break
            except GLib.Error:
                time.sleep(0.2)
        else:
            sys.exit("Orca did not start in the room.")
        self._orca("SpeechPresenter", "SetLogFileForTesting", GLib.Variant("(ss)", (SECRET, self.log)))
        self.keyboard = None

    def _orca(self, module, method, args):
        path = "/org/gnome/Orca1/Service" + ("/" + module if module else "")
        interface = "org.gnome.Orca1." + (module or "Service")
        return self.bus.call_sync(
            "org.gnome.Orca1.Service", path, interface, method, args, None, 0, 5000, None
        ).unpack()

    def start(self, command, name, env=None):
        """Starts a program of the room; its output goes to <name>.out there."""
        out = open(os.path.join(ROOM, name + ".out"), "w")
        process = subprocess.Popen(command, env=env, stdout=out, stderr=subprocess.STDOUT)
        self.started.append(process)
        return process

    def said(self, wait=1.2):
        """What Orca said since the last call, after `wait` seconds."""
        time.sleep(wait)
        out = []
        with open(self.log, encoding="utf-8") as log:
            log.seek(self.position)
            for line in log:
                record = json.loads(line)
                if record["kind"] != "interrupt":
                    out.append(record.get("text", ""))
            self.position = log.tell()
        return [text for text in out if text]

    def wake(self):
        """Orca notices a window that was there before any key only at the
        first key: a Shift, which does nothing."""
        self.keyboard = Keyboard()
        self.keyboard.tap_shift()
        return self.said(2)

    def press(self, combination, wait=1.2):
        self.keyboard.press(combination)
        return self.said(wait)

    def type(self, text, wait=1.2):
        self.keyboard.type(text)
        return self.said(wait)

    def notifications(self):
        """The notifications shown since the last call: each a dict with id,
        title, text and actions ({name: label})."""
        out = []
        if os.path.exists(self.notices):
            with open(self.notices, encoding="utf-8") as log:
                lines = log.readlines()
            out = [json.loads(line) for line in lines[self.notices_read:]]
            self.notices_read = len(lines)
        return [record for record in out if "id" in record]

    def click(self, notification, action="default", wait=2):
        """Clicks a notification, or one of its buttons, as a user would."""
        self.bus.call_sync(
            "org.freedesktop.Notifications", "/org/freedesktop/Notifications",
            "com.hrvojekatic.dodavo.TestNotifications", "Click",
            GLib.Variant("(us)", (notification["id"], action)), None, 0, 5000, None,
        )
        return self.said(wait)

    # The status icon on the panel.

    def _tray_item(self):
        """The bus name and path of the first status icon, or None."""
        try:
            items = self.bus.call_sync(
                "org.kde.StatusNotifierWatcher", "/StatusNotifierWatcher",
                "org.freedesktop.DBus.Properties", "Get",
                GLib.Variant("(ss)", ("org.kde.StatusNotifierWatcher", "RegisteredStatusNotifierItems")),
                None, 0, 5000, None,
            ).unpack()[0]
        except GLib.Error:
            return None
        if not items:
            return None
        name, slash, path = items[0].partition("/")
        return name, (slash + path) or "/StatusNotifierItem"

    def _tray_menu(self, name, path):
        """The menu of a status icon: (id, label, enabled, children) lists."""
        menu = self.bus.call_sync(
            name, path, "org.freedesktop.DBus.Properties", "Get",
            GLib.Variant("(ss)", ("org.kde.StatusNotifierItem", "Menu")), None, 0, 5000, None,
        ).unpack()[0]
        self.bus.call_sync(
            name, menu, "com.canonical.dbusmenu", "AboutToShow",
            GLib.Variant("(i)", (0,)), None, 0, 5000, None,
        )
        _revision, layout = self.bus.call_sync(
            name, menu, "com.canonical.dbusmenu", "GetLayout",
            GLib.Variant("(iias)", (0, -1, [])), None, 0, 5000, None,
        ).unpack()

        def read(node):
            number, properties, children = node
            label = "-" if properties.get("type") == "separator" else properties.get("label", "")
            return (number, label, properties.get("enabled", True), [read(c) for c in children])

        return menu, [read(child) for child in layout[2]]

    def tray(self):
        """The status icon as a panel has it: its id, title, tooltip, what a
        screen reader is told, icon, and the menu as lines (a submenu's items
        indented, a greyed item in brackets). None while there is no icon."""
        item = self._tray_item()
        if item is None:
            return None
        name, path = item
        properties = self.bus.call_sync(
            name, path, "org.freedesktop.DBus.Properties", "GetAll",
            GLib.Variant("(s)", ("org.kde.StatusNotifierItem",)), None, 0, 5000, None,
        ).unpack()[0]
        _menu, entries = self._tray_menu(name, path)
        lines = []

        def write(entries, depth):
            for _number, label, enabled, children in entries:
                lines.append("  " * depth + (label if enabled else f"[{label}]"))
                write(children, depth + 1)

        write(entries, 0)
        return {
            "id": properties.get("Id"),
            "title": properties.get("Title"),
            "tooltip": (properties.get("ToolTip") or ("", [], "", ""))[2],
            "said": properties.get("IconAccessibleDesc"),
            "icon_name": properties.get("IconName"),
            "icon_sizes": [width for width, _height, _data in properties.get("IconPixmap", [])],
            "menu": lines,
        }

    def tray_activate(self, wait=2):
        """Clicks the status icon itself."""
        name, path = self._tray_item()
        self.bus.call_sync(
            name, path, "org.kde.StatusNotifierItem", "Activate",
            GLib.Variant("(ii)", (0, 0)), None, 0, 5000, None,
        )
        return self.said(wait)

    def tray_choose(self, label, wait=2):
        """Chooses the item `label` of the status icon's menu."""
        name, path = self._tray_item()
        menu, entries = self._tray_menu(name, path)

        def find(entries):
            for number, text, _enabled, children in entries:
                if text.replace("_", "") == label:
                    return number
                found = find(children)
                if found is not None:
                    return found
            return None

        number = find(entries)
        if number is None:
            raise KeyError(label)
        self.bus.call_sync(
            name, menu, "com.canonical.dbusmenu", "Event",
            GLib.Variant("(isvu)", (number, "clicked", GLib.Variant("i", 0), 0)), None, 0, 5000, None,
        )
        return self.said(wait)

    # What is on the screen, as assistive technology sees it.

    def application(self, name="dodavo"):
        desktop = Atspi.get_desktop(0)
        for index in range(desktop.get_child_count()):
            child = desktop.get_child_at_index(index)
            if child and (child.get_name() or "").lower() == name:
                return child
        return None

    def windows(self, name="dodavo"):
        """The titles of the program's windows that show, the active one
        marked with a star."""
        application = self.application(name)
        out = []
        if application:
            for index in range(application.get_child_count()):
                window = application.get_child_at_index(index)
                states = window.get_state_set()
                if states.contains(Atspi.StateType.SHOWING):
                    star = "*" if states.contains(Atspi.StateType.ACTIVE) else ""
                    out.append(star + (window.get_name() or ""))
        return out

    def tree(self, name="dodavo", active_only=True):
        """The widgets of the program's windows, one line each: role, name
        and what state it is in."""
        lines = []

        def walk(node, depth):
            if node is None:
                return
            states = node.get_state_set()
            if depth > 0 and not states.contains(Atspi.StateType.SHOWING):
                return
            marks = [
                word
                for state, word in (
                    (Atspi.StateType.FOCUSED, "focused"),
                    (Atspi.StateType.CHECKED, "checked"),
                    (Atspi.StateType.SELECTED, "selected"),
                )
                if states.contains(state)
            ]
            if not states.contains(Atspi.StateType.SENSITIVE) and node.get_role_name() in (
                "button", "check box", "menu item", "text", "combo box",
            ):
                marks.append("disabled")
            text = ""
            try:
                if node.get_role_name() in ("label", "text"):
                    text = Atspi.Text.get_text(node, 0, -1) or ""
            except Exception:
                pass
            name = node.get_name() or text
            lines.append("  " * depth + f"{node.get_role_name()}: {name!r}" + (" [" + ", ".join(marks) + "]" if marks else ""))
            for index in range(node.get_child_count()):
                walk(node.get_child_at_index(index), depth + 1)

        application = self.application(name)
        if application:
            for index in range(application.get_child_count()):
                window = application.get_child_at_index(index)
                states = window.get_state_set()
                if not states.contains(Atspi.StateType.SHOWING):
                    continue
                if active_only and not states.contains(Atspi.StateType.ACTIVE):
                    continue
                walk(window, 0)
        return lines

    def close(self):
        for process in reversed(self.started):
            process.terminate()
        for process in self.started:
            try:
                process.wait(5)
            except subprocess.TimeoutExpired:
                process.kill()
