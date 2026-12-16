#!/usr/bin/python3
"""The room's panel: it takes the status icons that programs register
(StatusNotifierItem) and shows none. A test reads an icon and its menu, and
clicks them, through `Room.tray` and its neighbours."""

from gi.repository import Gio, GLib

XML = """
<node>
  <interface name="org.kde.StatusNotifierWatcher">
    <method name="RegisterStatusNotifierItem"><arg type="s" direction="in"/></method>
    <method name="RegisterStatusNotifierHost"><arg type="s" direction="in"/></method>
    <property name="RegisteredStatusNotifierItems" type="as" access="read"/>
    <property name="IsStatusNotifierHostRegistered" type="b" access="read"/>
    <property name="ProtocolVersion" type="i" access="read"/>
    <signal name="StatusNotifierItemRegistered"><arg type="s"/></signal>
    <signal name="StatusNotifierItemUnregistered"><arg type="s"/></signal>
    <signal name="StatusNotifierHostRegistered"/>
  </interface>
</node>
"""
PATH = "/StatusNotifierWatcher"
NAME = "org.kde.StatusNotifierWatcher"
items = []


def gone(connection, _sender, _path, _interface, _signal, parameters):
    name, _old, new = parameters.unpack()
    if new:
        return
    for item in [item for item in items if item.split("/")[0] in (name,)]:
        items.remove(item)
        connection.emit_signal(
            None, PATH, NAME, "StatusNotifierItemUnregistered", GLib.Variant("(s)", (item,))
        )


def call(connection, sender, path, interface, method, parameters, invocation):
    if method == "RegisterStatusNotifierItem":
        service = parameters.unpack()[0]
        # A bus name, or a path of the caller's.
        item = sender + service if service.startswith("/") else service
        if item not in items:
            items.append(item)
            connection.emit_signal(
                None, PATH, NAME, "StatusNotifierItemRegistered", GLib.Variant("(s)", (item,))
            )
    invocation.return_value(None)


def get(connection, sender, path, interface, name):
    if name == "RegisteredStatusNotifierItems":
        return GLib.Variant("as", items)
    if name == "IsStatusNotifierHostRegistered":
        return GLib.Variant("b", True)
    return GLib.Variant("i", 0)


def acquired(connection, _name):
    for interface in Gio.DBusNodeInfo.new_for_xml(XML).interfaces:
        connection.register_object(PATH, interface, call, get, None)
    connection.signal_subscribe(
        "org.freedesktop.DBus", "org.freedesktop.DBus", "NameOwnerChanged",
        "/org/freedesktop/DBus", None, Gio.DBusSignalFlags.NONE, gone,
    )


Gio.bus_own_name(Gio.BusType.SESSION, NAME, 0, acquired, None, None)
GLib.MainLoop().run()
