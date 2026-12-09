"""StatusNotifierItem and DBusMenu implementation, independent of GTK."""
import importlib
import os
from contextlib import suppress

import gi

gi.require_version('GdkPixbuf', '2.0')
Gio = importlib.import_module('gi.repository.Gio')
GLib = importlib.import_module('gi.repository.GLib')
GdkPixbuf = importlib.import_module('gi.repository.GdkPixbuf')


INTROSPECTION = '''<node>
 <interface name="org.kde.StatusNotifierItem">
  <method name="Activate"><arg type="i" direction="in"/><arg type="i" direction="in"/></method>
  <method name="SecondaryActivate"><arg type="i" direction="in"/><arg type="i" direction="in"/></method>
  <method name="ContextMenu"><arg type="i" direction="in"/><arg type="i" direction="in"/></method>
  <method name="Scroll"><arg type="i" direction="in"/><arg type="s" direction="in"/></method>
  <property name="Category" type="s" access="read"/><property name="Id" type="s" access="read"/>
  <property name="Title" type="s" access="read"/><property name="Status" type="s" access="read"/>
  <property name="ItemIsMenu" type="b" access="read"/><property name="Menu" type="o" access="read"/>
  <property name="IconName" type="s" access="read"/><property name="IconPixmap" type="a(iiay)" access="read"/>
  <property name="ToolTip" type="(sa(iiay)ss)" access="read"/>
  <signal name="NewIcon"/><signal name="NewToolTip"/>
 </interface>
 <interface name="com.canonical.dbusmenu">
  <method name="GetLayout"><arg type="i" direction="in"/><arg type="i" direction="in"/><arg type="as" direction="in"/><arg type="u" direction="out"/><arg type="(ia{sv}av)" direction="out"/></method>
  <method name="GetGroupProperties"><arg type="ai" direction="in"/><arg type="as" direction="in"/><arg type="a(ia{sv})" direction="out"/></method>
  <method name="GetProperty"><arg type="i" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="out"/></method>
  <method name="Event"><arg type="i" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="in"/><arg type="u" direction="in"/></method>
  <method name="AboutToShow"><arg type="i" direction="in"/><arg type="b" direction="out"/></method>
  <property name="Version" type="u" access="read"/><property name="TextDirection" type="s" access="read"/>
  <property name="Status" type="s" access="read"/><property name="IconThemePath" type="as" access="read"/>
  <signal name="LayoutUpdated"><arg type="u"/><arg type="i"/></signal>
 </interface>
</node>'''


def load_icon_pixmaps(logo_path, sizes=(24, 48)):
    if not logo_path:
        return []
    result = []
    try:
        for size in sizes:
            pixbuf = GdkPixbuf.Pixbuf.new_from_file_at_scale(logo_path, size, size, True)
            width, height = pixbuf.get_width(), pixbuf.get_height()
            channels, stride = pixbuf.get_n_channels(), pixbuf.get_rowstride()
            pixels = pixbuf.get_pixels()
            data = bytearray(size * size * 4)
            left, top = (size - width) // 2, (size - height) // 2
            for y in range(height):
                for x in range(width):
                    src = y * stride + x * channels
                    dest = ((y + top) * size + x + left) * 4
                    data[dest:dest+4] = bytes((pixels[src+3] if channels == 4 else 255, pixels[src], pixels[src+1], pixels[src+2]))
            result.append((size, size, bytes(data)))
    except (GLib.Error, OSError, ValueError, TypeError):
        return []
    return result


def compile_dbusmenu(menu_spec):
    nodes = {0: {'id': 0, 'kind': 'submenu', 'children': []}}
    commands = {}
    def visit(items, parent):
        for item in items:
            node_id = len(nodes)
            node = dict(item)
            children = node.pop('children', [])
            node['id'] = node_id
            node['children'] = []
            nodes[node_id] = node
            nodes[parent]['children'].append(node_id)
            if isinstance(node.get('command'), dict):
                commands[node_id] = node['command']
            visit(children, node_id)
    visit(menu_spec, 0)
    return nodes, commands


def _properties(node, requested):
    kind = node.get('kind', 'normal')
    props = {'visible': GLib.Variant('b', True), 'enabled': GLib.Variant('b', True)}
    if node.get('label') is not None:
        props['label'] = GLib.Variant('s', str(node['label']))
    if kind == 'separator':
        props['type'] = GLib.Variant('s', 'separator')
    if kind == 'submenu':
        props['children-display'] = GLib.Variant('s', 'submenu')
    if kind in ('check', 'radio'):
        props['toggle-type'] = GLib.Variant('s', 'checkmark' if kind == 'check' else 'radio')
        props['toggle-state'] = GLib.Variant('i', 1 if node.get('checked') else 0)
    return {key: value for key, value in props.items() if not requested or key in requested}


def build_layout_variant(nodes, root_id, depth, props):
    node = nodes[root_id]
    children = []
    if depth != 0:
        for child in node['children']:
            inner = build_layout_variant(nodes, child, depth - 1 if depth > 0 else -1, props)
            children.append(GLib.Variant('(ia{sv}av)', inner))
    return (root_id, _properties(node, props), children)


def build_group_properties(nodes, ids, props):
    return [(node_id, _properties(nodes[node_id], props)) for node_id in ids if node_id in nodes]


class StatusNotifierTray:
    def __init__(self, on_activate=None, on_command=None, on_secondary=None):
        self.on_activate = on_activate
        self.on_command = on_command
        self.on_secondary = on_secondary
        self.bus_name = f'org.kde.StatusNotifierItem-{os.getpid()}-1'
        self.available = False
        self.connection = None
        self.registrations = []
        self.owner_id = 0
        self.watch_id = 0
        self.revision = 0
        self.menu_spec = []
        self.nodes, self.commands = compile_dbusmenu([])
        self.pixmaps = []
        self.logo_path = None
        self.tooltip = ''
        try:
            self.connection = Gio.bus_get_sync(Gio.BusType.SESSION, None)
            info = Gio.DBusNodeInfo.new_for_xml(INTROSPECTION)
            for path, interface in (('/StatusNotifierItem', info.interfaces[0]), ('/MenuBar', info.interfaces[1])):
                reg = self.connection.register_object(path, interface, self._method_call, self._get_property, None)
                if not reg:
                    raise RuntimeError('Unable to export tray object')
                self.registrations.append(reg)
            self.owner_id = Gio.bus_own_name_on_connection(self.connection, self.bus_name, Gio.BusNameOwnerFlags.NONE, None, None)
            self.watch_id = Gio.bus_watch_name(Gio.BusType.SESSION, 'org.kde.StatusNotifierWatcher', Gio.BusNameWatcherFlags.NONE, self._watcher_appeared, None)
            self.available = True
        except (GLib.Error, OSError, RuntimeError):
            self.stop()

    def _watcher_appeared(self, connection, _name, _owner):
        connection.call('org.kde.StatusNotifierWatcher', '/StatusNotifierWatcher', 'org.kde.StatusNotifierWatcher', 'RegisterStatusNotifierItem', GLib.Variant('(s)', (self.bus_name,)), None, Gio.DBusCallFlags.NONE, -1, None, None)

    def _signal(self, path, interface, name, parameters=None):
        if self.connection and self.available:
            with suppress(GLib.Error):
                self.connection.emit_signal(None, path, interface, name, parameters)

    def sync(self, menu_spec, logo_path=None, tooltip=''):
        if menu_spec != self.menu_spec:
            self.menu_spec = menu_spec
            self.nodes, self.commands = compile_dbusmenu(menu_spec)
            self.revision += 1
            self._signal('/MenuBar', 'com.canonical.dbusmenu', 'LayoutUpdated', GLib.Variant('(ui)', (self.revision, 0)))
        if logo_path != self.logo_path:
            self.logo_path = logo_path
            self.pixmaps = load_icon_pixmaps(logo_path)
            self._signal('/StatusNotifierItem', 'org.kde.StatusNotifierItem', 'NewIcon')
        if tooltip != self.tooltip:
            self.tooltip = tooltip
            self._signal('/StatusNotifierItem', 'org.kde.StatusNotifierItem', 'NewToolTip')

    def event(self, node_id, event_id):
        if event_id == 'clicked' and node_id in self.commands and self.on_command:
            self.on_command(self.commands[node_id])

    def _get_property(self, _connection, _sender, _path, interface, name):
        if interface == 'org.kde.StatusNotifierItem':
            # COSMIC only renders IconPixmap when IconName is empty.
            icon_name = '' if self.pixmaps else 'applications-other'
            values = {'Category': ('s', 'ApplicationStatus'), 'Id': ('s', 'gemini-chan-overlay'), 'Title': ('s', 'Gemini-chan'), 'Status': ('s', 'Active'), 'ItemIsMenu': ('b', False), 'Menu': ('o', '/MenuBar'), 'IconName': ('s', icon_name), 'IconPixmap': ('a(iiay)', self.pixmaps), 'ToolTip': ('(sa(iiay)ss)', (icon_name, self.pixmaps, 'Gemini-chan', self.tooltip))}
        else:
            values = {'Version': ('u', 4), 'TextDirection': ('s', 'ltr'), 'Status': ('s', 'normal'), 'IconThemePath': ('as', [])}
        return GLib.Variant(*values[name]) if name in values else None

    def _method_call(self, _connection, _sender, _path, interface, method, parameters, invocation):
        args = parameters.unpack()
        if interface == 'org.kde.StatusNotifierItem':
            if method == 'Activate' and self.on_activate:
                self.on_activate()
            elif method == 'SecondaryActivate' and self.on_secondary:
                self.on_secondary()
            invocation.return_value(None)
            return
        if method == 'GetLayout':
            node_id, depth, props = args
            if node_id not in self.nodes:
                invocation.return_dbus_error('com.canonical.dbusmenu.Error.InvalidMenuItem', 'Unknown menu item')
                return
            invocation.return_value(GLib.Variant('(u(ia{sv}av))', (self.revision, build_layout_variant(self.nodes, node_id, depth, props))))
        elif method == 'GetGroupProperties':
            invocation.return_value(GLib.Variant('(a(ia{sv}))', (build_group_properties(self.nodes, args[0], args[1]),)))
        elif method == 'GetProperty':
            node = self.nodes.get(args[0])
            value = _properties(node, [args[1]]).get(args[1]) if node else None
            if value is None:
                invocation.return_dbus_error('com.canonical.dbusmenu.Error.InvalidProperty', 'Unknown property')
            else:
                invocation.return_value(GLib.Variant('(v)', (value,)))
        elif method == 'Event':
            self.event(args[0], args[1])
            invocation.return_value(None)
        elif method == 'AboutToShow':
            invocation.return_value(GLib.Variant('(b)', (False,)))
        else:
            invocation.return_dbus_error('org.freedesktop.DBus.Error.UnknownMethod', method)

    def stop(self):
        self.available = False
        if self.watch_id:
            Gio.bus_unwatch_name(self.watch_id)
            self.watch_id = 0
        if self.owner_id:
            Gio.bus_unown_name(self.owner_id)
            self.owner_id = 0
        if self.connection:
            for registration in self.registrations:
                self.connection.unregister_object(registration)
        self.registrations = []
        self.connection = None
