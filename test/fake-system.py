#!/usr/bin/env python3
"""fake-system.py DIR: logind, polkit and polkit's helper on a private bus, so that locking and
permission questions can be tested without touching the real ones. Run it inside
`dbus-daemon --session --address=unix:path=DIR/bus`, with DBUS_SYSTEM_BUS_ADDRESS set to that.
Lines in DIR/cmd: lock, sleep, wake, ask MESSAGE, cancel. DIR/system.log says what happened.
The helper's password is "right"."""
import os, sys, socket, threading, dbus, dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib
D = sys.argv[1]
log = open(f"{D}/system.log", "a", buffering=1)
def say(*a): print(*a, file=log)
DBusGMainLoop(set_as_default=True)
bus = dbus.bus.BusConnection(os.environ["DBUS_SYSTEM_BUS_ADDRESS"])
names = [dbus.service.BusName(n, bus) for n in ("org.freedesktop.login1", "org.freedesktop.PolicyKit1")]
L, S = "/org/freedesktop/login1", "/org/freedesktop/login1/session/_31"
held = []
class Manager(dbus.service.Object):
    @dbus.service.method("org.freedesktop.login1.Manager", in_signature="s", out_signature="o")
    def GetSession(self, id): return dbus.ObjectPath(S)
    @dbus.service.method("org.freedesktop.login1.Manager", in_signature="ssss", out_signature="h")
    def Inhibit(self, what, who, why, mode):
        r, w = os.pipe()
        held.append(r)
        say("inhibit", what, who, mode)
        def ended(fd, cond):
            say("released"); os.close(fd); held.remove(fd); return False
        GLib.io_add_watch(r, GLib.IO_HUP, ended)
        f = dbus.types.UnixFd(w); os.close(w)
        return f
    @dbus.service.method("org.freedesktop.login1.Manager", in_signature="b")
    def Suspend(self, i): say("SUSPEND")
    @dbus.service.method("org.freedesktop.login1.Manager", in_signature="b")
    def Reboot(self, i): say("REBOOT")
    @dbus.service.method("org.freedesktop.login1.Manager", in_signature="b")
    def PowerOff(self, i): say("POWEROFF")
    @dbus.service.signal("org.freedesktop.login1.Manager", signature="b")
    def PrepareForSleep(self, b): pass
class Session(dbus.service.Object):
    @dbus.service.signal("org.freedesktop.login1.Session", signature="")
    def Lock(self): pass
class Authority(dbus.service.Object):
    agent = None
    @dbus.service.method("org.freedesktop.PolicyKit1.Authority", in_signature="(sa{sv})ss", sender_keyword="who")
    def RegisterAuthenticationAgent(self, subject, locale, path, who=None):
        say("agent", subject[0], dict(subject[1])["session-id"], path)
        self.agent = bus.get_object(who, path, introspect=False)
manager, session, authority = Manager(bus, L), Session(bus, S), Authority(bus, "/org/freedesktop/PolicyKit1/Authority")
def ask(text):
    who = dbus.Array([dbus.Struct(("unix-user", dbus.Dictionary({"uid": dbus.UInt32(os.getuid())}, signature="sv")))], signature="(sa{sv})")
    authority.agent.BeginAuthentication("org.test.action", text, "", dbus.Dictionary({}, signature="ss"), "cookie", who,
        dbus_interface="org.freedesktop.PolicyKit1.AuthenticationAgent", reply_handler=lambda: say("ask: allowed"), error_handler=lambda e: say("ask:", e.get_dbus_name()), timeout=600)
def command(line):
    c, _, rest = line.strip().partition(" ")
    if c == "lock": session.Lock()
    if c in ("sleep", "wake"): manager.PrepareForSleep(c == "sleep")
    if c == "ask": ask(rest)
    if c == "cancel": authority.agent.CancelAuthentication("cookie", dbus_interface="org.freedesktop.PolicyKit1.AuthenticationAgent")
def commands():
    while True:
        with open(f"{D}/cmd") as f:
            for l in f: GLib.idle_add(command, l)
def helper():
    p = f"{D}/helper"
    if os.path.exists(p): os.unlink(p)
    s = socket.socket(socket.AF_UNIX); s.bind(p); s.listen()
    while True:
        c = s.accept()[0]; f = c.makefile("rw")
        user, cookie = f.readline().strip(), f.readline().strip()
        def out(t): f.write(t + "\n"); f.flush()
        out("PAM_PROMPT_ECHO_OFF Password: ")
        ok = f.readline().strip() == "right"
        if ok:
            out("PAM_TEXT_INFO One more \\303\\244"); out("PAM_PROMPT_ECHO_ON Code: ")
            ok = f.readline().strip() == "123"
        say("helper", user, cookie, ok)
        out("SUCCESS" if ok else "FAILURE"); c.close()
if not os.path.exists(f"{D}/cmd"): os.mkfifo(f"{D}/cmd")
for t in (commands, helper): threading.Thread(target=t, daemon=True).start()
say("ready")
GLib.MainLoop().run()
