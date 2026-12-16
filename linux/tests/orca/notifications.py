#!/usr/bin/python3
"""The room's notification service: it shows nothing, writes each
notification to notifications.jsonl in the room's folder, and lets a test
click one (the method Click of the interface below)."""

import json
import os

from gi.repository import Gio, GLib

XML = """
<node>
  <interface name="org.freedesktop.Notifications">
    <method name="Notify">
      <arg type="s" direction="in"/><arg type="u" direction="in"/><arg type="s" direction="in"/>
      <arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="as" direction="in"/>
      <arg type="a{sv}" direction="in"/><arg type="i" direction="in"/>
      <arg type="u" direction="out"/>
    </method>
    <method name="CloseNotification"><arg type="u" direction="in"/></method>
    <method name="GetCapabilities"><arg type="as" direction="out"/></method>
    <method name="GetServerInformation">
      <arg type="s" direction="out"/><arg type="s" direction="out"/>
      <arg type="s" direction="out"/><arg type="s" direction="out"/>
    </method>
    <signal name="NotificationClosed"><arg type="u"/><arg type="u"/></signal>
    <signal name="ActionInvoked"><arg type="u"/><arg type="s"/></signal>
  </interface>
  <interface name="com.hrvojekatic.dodavo.TestNotifications">
    <method name="Click"><arg type="u" direction="in"/><arg type="s" direction="in"/></method>
  </interface>
</node>
"""
PATH = "/org/freedesktop/Notifications"
LOG = os.path.join(os.environ["DODAVO_ROOM"], "notifications.jsonl")
count = 0


def write(record):
    with open(LOG, "a", encoding="utf-8") as log:
        log.write(json.dumps(record) + "\n")


def call(connection, sender, path, interface, method, parameters, invocation):
    global count
    if method == "Notify":
        _app, replaces, _icon, summary, body, actions, _hints, _timeout = parameters.unpack()
        count += 1
        number = replaces or count
        labels = dict(zip(actions[0::2], actions[1::2]))
        write({"id": number, "title": summary, "text": body, "actions": labels})
        invocation.return_value(GLib.Variant("(u)", (number,)))
    elif method == "CloseNotification":
        write({"closed": parameters.unpack()[0]})
        invocation.return_value(None)
    elif method == "GetCapabilities":
        invocation.return_value(GLib.Variant("(as)", (["actions", "body"],)))
    elif method == "GetServerInformation":
        invocation.return_value(GLib.Variant("(ssss)", ("room", "dodavo", "1", "1.2")))
    elif method == "Click":
        number, action = parameters.unpack()
        connection.emit_signal(
            None, PATH, "org.freedesktop.Notifications", "ActionInvoked",
            GLib.Variant("(us)", (number, action)),
        )
        invocation.return_value(None)


def acquired(connection, _name):
    for interface in Gio.DBusNodeInfo.new_for_xml(XML).interfaces:
        connection.register_object(PATH, interface, call, None, None)


open(LOG, "a").close()
Gio.bus_own_name(Gio.BusType.SESSION, "org.freedesktop.Notifications", 0, acquired, None, None)
GLib.MainLoop().run()
