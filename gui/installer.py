#!/usr/bin/env python3
"""macshell installer: a GTK 4 window around install.sh, by Rafael Nuansa.

Run it from the app menu entry (through install-gui.sh), or directly.
`installer.py --askpass PROMPT` is the password dialog that sudo calls (see askpass.sh).
"""
import os
import subprocess
import sys
import threading

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, Gdk, Gio, GLib, Gtk  # noqa: E402

HERE = os.path.dirname(os.path.realpath(__file__))
ROOT = os.path.dirname(HERE)
LOGO = os.path.join(ROOT, "assets", "macshell-logo.svg")
LOG = os.path.join(os.environ.get("XDG_CACHE_HOME", os.path.expanduser("~/.cache")), "macshell-install.log")
APP_ID = "io.github.rafaelnuansa.macshell.Installer"
VERSION = "0.1.0"

CSS = """
.hero-title { font-size: 30pt; font-weight: 800; letter-spacing: -0.02em; }
.hero-sub { opacity: 0.7; }
.credit { font-size: 9pt; opacity: 0.55; letter-spacing: 0.04em; }
.log { font-family: monospace; font-size: 9pt; }
.hello { font-size: 64pt; font-weight: 300; letter-spacing: -0.02em; }
"""

# Greetings shown one after another on the first screen, like the macOS setup assistant.
GREETINGS = ["Hello", "Halo", "Bonjour", "Hola", "Hallo", "Ciao", "こんにちは", "你好",
             "Привет", "مرحبا", "Olá", "Hello"]


def logo(size):
    """The macshell logo at a fixed size, or a stock icon when the file is missing."""
    if os.path.exists(LOGO):
        img = Gtk.Image.new_from_file(LOGO)
    else:
        img = Gtk.Image.new_from_icon_name("applications-system-symbolic")
    img.set_pixel_size(size)
    img.set_halign(Gtk.Align.CENTER)
    return img


def label(text, css=None, wrap=True, xalign=0.5):
    lab = Gtk.Label(label=text, wrap=wrap, xalign=xalign, justify=Gtk.Justification.CENTER if xalign == 0.5 else Gtk.Justification.LEFT)
    for c in css or []:
        lab.add_css_class(c)
    return lab


def column(spacing=18, margin=32):
    box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=spacing)
    box.set_margin_top(margin)
    box.set_margin_bottom(margin)
    box.set_margin_start(margin)
    box.set_margin_end(margin)
    return box


class Installer(Adw.ApplicationWindow):
    def __init__(self, app):
        super().__init__(application=app, title="macshell installer", default_width=620, default_height=700)
        self.action = "install"
        self.running = False
        self.status = 0

        self.stack = Gtk.Stack(transition_type=Gtk.StackTransitionType.SLIDE_LEFT_RIGHT, transition_duration=250)
        self.stack.add_named(self.hello_page(), "hello")
        self.stack.add_named(self.welcome_page(), "welcome")
        self.stack.add_named(self.choose_page(), "choose")
        self.stack.add_named(self.confirm_page(), "confirm")
        self.stack.add_named(self.progress_page(), "progress")
        self.stack.add_named(self.done_page(), "done")
        self.stack.set_visible_child_name("hello")
        self.hello_index = 0
        self.hello_timer = GLib.timeout_add(1100, self.next_hello)

        header = Adw.HeaderBar()
        title = Adw.WindowTitle(title="macshell", subtitle="by Rafael Nuansa")
        header.set_title_widget(title)
        about = Gtk.Button(icon_name="help-about-symbolic", tooltip_text="About")
        about.connect("clicked", self.show_about)
        header.pack_end(about)

        view = Adw.ToolbarView()
        view.add_top_bar(header)
        view.set_content(self.stack)
        self.set_content(view)
        self.connect("close-request", self.on_close)

    # Pages

    def hello_page(self):
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, valign=Gtk.Align.CENTER, halign=Gtk.Align.CENTER)
        self.hello_stack = Gtk.Stack(transition_type=Gtk.StackTransitionType.CROSSFADE, transition_duration=600)
        for i, word in enumerate(GREETINGS):
            self.hello_stack.add_named(label(word, ["hello"]), f"w{i}")
        box.append(self.hello_stack)
        # A click skips the greetings.
        click = Gtk.GestureClick()
        click.connect("pressed", lambda *_: self.finish_hello())
        box.add_controller(click)
        box.set_hexpand(True)
        box.set_vexpand(True)
        return box

    def next_hello(self):
        self.hello_index += 1
        if self.hello_index >= len(GREETINGS):
            self.hello_timer = 0  # this timer is done; finish_hello must not remove it
            self.finish_hello()
            return False
        self.hello_stack.set_visible_child_name(f"w{self.hello_index}")
        return True

    def finish_hello(self):
        if self.hello_timer:
            GLib.source_remove(self.hello_timer)
            self.hello_timer = 0
        self.show("welcome")

    def welcome_page(self):
        box = column(spacing=16, margin=40)
        box.set_valign(Gtk.Align.CENTER)
        box.append(logo(128))
        box.append(label("Welcome to macshell", ["hero-title"]))
        box.append(label("Set up macshell on this computer in a few steps.", ["hero-sub"]))
        box.append(label("Light on memory and CPU, drawn straight to the screen.", ["hero-sub"]))
        box.append(label("by Rafael Nuansa", ["credit"]))
        go = Gtk.Button(label="Continue", halign=Gtk.Align.CENTER, margin_top=12)
        go.add_css_class("suggested-action")
        go.add_css_class("pill")
        go.connect("clicked", lambda *_: self.show("choose"))
        box.append(go)
        return box

    def choose_page(self):
        box = column()
        box.append(label("What would you like to do?", ["title-2"], xalign=0))

        self.install_row = Adw.ActionRow(title="Install or update", subtitle="Build macshell and set it up for your desktop")
        self.remove_row = Adw.ActionRow(title="Remove", subtitle="Take macshell away; your settings stay")
        first = Gtk.CheckButton()
        second = Gtk.CheckButton(group=first)
        first.set_active(True)
        first.connect("toggled", lambda b: b.get_active() and self.set_action("install"))
        second.connect("toggled", lambda b: b.get_active() and self.set_action("remove"))
        for row, btn in ((self.install_row, first), (self.remove_row, second)):
            row.add_prefix(btn)
            row.set_activatable_widget(btn)
        rows = Gtk.ListBox(selection_mode=Gtk.SelectionMode.NONE)
        rows.add_css_class("boxed-list")
        rows.append(self.install_row)
        rows.append(self.remove_row)
        box.append(rows)

        self.options = Gtk.ListBox(selection_mode=Gtk.SelectionMode.NONE)
        self.options.add_css_class("boxed-list")
        self.autostart = Adw.SwitchRow(title="Start at login", subtitle="Run macshell now and every time you log in")
        self.autostart.set_active(True)
        self.greeter = Adw.SwitchRow(title="Login screen", subtitle="Use macshell as the login screen too (needs your password)")
        self.options.append(self.autostart)
        self.options.append(self.greeter)
        box.append(self.options)

        nxt = Gtk.Button(label="Continue", halign=Gtk.Align.END, margin_top=12)
        nxt.add_css_class("suggested-action")
        nxt.add_css_class("pill")
        nxt.connect("clicked", lambda *_: self.show("confirm"))
        box.append(nxt)
        return self.scroll(box)

    def confirm_page(self):
        box = column()
        self.confirm_title = label("", ["title-2"], xalign=0)
        box.append(self.confirm_title)
        self.confirm_steps = Gtk.ListBox(selection_mode=Gtk.SelectionMode.NONE)
        self.confirm_steps.add_css_class("boxed-list")
        box.append(self.confirm_steps)
        self.confirm_note = label("", ["dim-label"], xalign=0)
        box.append(self.confirm_note)

        buttons = Gtk.Box(spacing=12, halign=Gtk.Align.END, margin_top=12)
        back = Gtk.Button(label="Back")
        back.connect("clicked", lambda *_: self.show("choose"))
        self.go_button = Gtk.Button()
        self.go_button.connect("clicked", lambda *_: self.start())
        buttons.append(back)
        buttons.append(self.go_button)
        box.append(buttons)
        return self.scroll(box)

    def progress_page(self):
        box = column(spacing=14)
        box.set_valign(Gtk.Align.CENTER)
        self.spinner = Gtk.Spinner(width_request=48, height_request=48)
        box.append(self.spinner)
        self.progress_title = label("Working on macshell", ["title-2"])
        box.append(self.progress_title)
        self.progress_sub = label("This takes a few minutes the first time.", ["dim-label"])
        box.append(self.progress_sub)

        expander = Gtk.Expander(label="Details")
        self.log_view = Gtk.TextView(editable=False, cursor_visible=False, monospace=True, wrap_mode=Gtk.WrapMode.WORD_CHAR)
        self.log_view.add_css_class("log")
        self.log_view.set_top_margin(8)
        self.log_view.set_bottom_margin(8)
        self.log_view.set_left_margin(10)
        self.log_view.set_right_margin(10)
        self.log_end = self.log_view.get_buffer().create_mark("end", self.log_view.get_buffer().get_end_iter(), False)
        scroll = Gtk.ScrolledWindow(min_content_height=220, child=self.log_view)
        scroll.add_css_class("card")
        expander.set_child(scroll)
        box.append(expander)
        return box

    def done_page(self):
        box = column(spacing=14)
        box.set_valign(Gtk.Align.CENTER)
        self.done_icon = Gtk.Image.new_from_icon_name("emblem-ok-symbolic")
        self.done_icon.set_pixel_size(96)
        box.append(self.done_icon)
        self.done_title = label("", ["title-1"])
        box.append(self.done_title)
        self.done_text = label("", ["dim-label"])
        box.append(self.done_text)
        buttons = Gtk.Box(spacing=12, halign=Gtk.Align.CENTER, margin_top=12)
        self.retry = Gtk.Button(label="Back")
        self.retry.connect("clicked", lambda *_: self.show("choose"))
        self.close_button = Gtk.Button(label="Close")
        self.close_button.add_css_class("suggested-action")
        self.close_button.add_css_class("pill")
        self.close_button.connect("clicked", lambda *_: self.close())
        buttons.append(self.retry)
        buttons.append(self.close_button)
        box.append(buttons)
        return box

    def scroll(self, child):
        clamp = Adw.Clamp(maximum_size=520, child=child)
        return Gtk.ScrolledWindow(child=clamp, hscrollbar_policy=Gtk.PolicyType.NEVER)

    # Flow

    def show(self, name):
        if name == "confirm":
            self.fill_confirm()
        self.stack.set_visible_child_name(name)

    def set_action(self, action):
        self.action = action
        self.options.set_visible(action == "install")

    def fill_confirm(self):
        for child in list(self.confirm_steps):
            self.confirm_steps.remove(child)
        if self.action == "install":
            self.confirm_title.set_label("Ready to install")
            steps = [
                ("Build macshell", "A few minutes the first time"),
                ("Install the program", "Goes to /usr/local/bin; asks for your password"),
                ("Set up your files", "Settings you already have are kept"),
            ]
            if self.autostart.get_active():
                steps.append(("Start at login", "macshell starts now and with every session"))
            if self.greeter.get_active():
                steps.append(("Login screen", "macshell becomes the login screen (greetd)"))
            self.go_button.set_label("Install")
            self.go_button.remove_css_class("destructive-action")
            self.go_button.add_css_class("suggested-action")
            self.confirm_note.set_label("An app menu entry for macshell Installer is added too.")
        else:
            self.confirm_title.set_label("Ready to remove")
            steps = [
                ("Stop the service", "macshell stops and will not start at login"),
                ("Remove the program", "/usr/local/bin/macshell and the AI providers"),
            ]
            self.go_button.set_label("Remove")
            self.go_button.remove_css_class("suggested-action")
            self.go_button.add_css_class("destructive-action")
            self.confirm_note.set_label("Your settings in ~/.config/niri/macshell stay.")
        for title, sub in steps:
            row = Adw.ActionRow(title=title, subtitle=sub)
            row.add_prefix(Gtk.Image.new_from_icon_name("emblem-ok-symbolic"))
            self.confirm_steps.append(row)

    def start(self):
        args = ["./install.sh", "--yes"]
        if self.action == "remove":
            args = ["./install.sh", "--uninstall", "--yes"]
        else:
            if not self.autostart.get_active():
                args.append("--no-start")
            if self.greeter.get_active():
                args.append("--greeter")
        self.running = True
        self.status = 0
        self.log_view.get_buffer().set_text("")
        self.spinner.start()
        self.progress_title.set_label("Working on macshell" if self.action == "install" else "Removing macshell")
        self.show("progress")
        threading.Thread(target=self.run_installer, args=(args,), daemon=True).start()

    def run_installer(self, args):
        env = dict(os.environ, SUDO_ASKPASS=os.path.join(HERE, "askpass.sh"))
        os.makedirs(os.path.dirname(LOG), exist_ok=True)
        with open(LOG, "w") as log:
            proc = subprocess.Popen(args, cwd=ROOT, env=env, stdin=subprocess.DEVNULL,
                                    stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, bufsize=1)
            for line in proc.stdout:
                log.write(line)
                GLib.idle_add(self.append_log, line)
            status = proc.wait()
        GLib.idle_add(self.finished, status)

    def append_log(self, line):
        buf = self.log_view.get_buffer()
        buf.insert(buf.get_end_iter(), line)
        buf.move_mark(self.log_end, buf.get_end_iter())
        self.log_view.scroll_mark_onscreen(self.log_end)
        return False

    def finished(self, status):
        self.running = False
        self.status = status
        self.spinner.stop()
        if status == 0 and self.action == "install":
            self.done_icon.set_from_icon_name("emblem-ok-symbolic")
            self.done_title.set_label("macshell is installed")
            self.done_text.set_label("Press Mod+Shift+/ in niri to see the shortcuts,\nor Mod+Comma for Settings.")
        elif status == 0:
            self.done_icon.set_from_icon_name("emblem-ok-symbolic")
            self.done_title.set_label("macshell is removed")
            self.done_text.set_label("Your settings are still in ~/.config/niri/macshell.")
        else:
            self.done_icon.set_from_icon_name("dialog-error-symbolic")
            self.done_title.set_label("The installation did not finish")
            self.done_text.set_label(f"The full log is in {LOG}.")
        self.show("done")
        return False

    def on_close(self, *_):
        if self.running:
            dialog = Adw.MessageDialog(transient_for=self, heading="Still installing",
                                       body="Closing now stops the installation. Wait a moment, or close anyway?")
            dialog.add_response("wait", "Keep Waiting")
            dialog.add_response("close", "Close Anyway")
            dialog.set_response_appearance("close", Adw.ResponseAppearance.DESTRUCTIVE)
            dialog.connect("response", lambda _d, r: r == "close" and self.destroy())
            dialog.present()
            return True
        return False

    def show_about(self, *_):
        about = Adw.AboutWindow(transient_for=self, application_name="macshell", application_icon="applications-system",
                                developer_name="Rafael Nuansa", version=VERSION,
                                copyright="© 2026 Rafael Nuansa", license_type=Gtk.License.MIT_X11,
                                website="https://github.com/rafaelnuansa/macshell",
                                issue_url="https://github.com/rafaelnuansa/macshell/issues",
                                comments="A macOS-style desktop shell for the niri compositor.")
        about.present()


class InstallerApp(Adw.Application):
    def __init__(self):
        super().__init__(application_id=APP_ID, flags=Gio.ApplicationFlags.DEFAULT_FLAGS)
        self.connect("startup", self.on_startup)
        self.connect("activate", self.on_activate)

    def on_startup(self, _app):
        provider = Gtk.CssProvider()
        provider.load_from_string(CSS)
        Gtk.StyleContext.add_provider_for_display(Gdk.Display.get_default(), provider,
                                                  Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)

    def on_activate(self, _app):
        win = self.get_active_window() or Installer(self)
        win.present()


class Askpass(Adw.Application):
    """The password dialog for sudo: prints the password to stdout, exits 1 on cancel."""

    def __init__(self, prompt):
        super().__init__(application_id=APP_ID + ".Askpass", flags=Gio.ApplicationFlags.NON_UNIQUE)
        self.prompt = prompt
        self.connect("activate", self.on_activate)
        self.answer = None

    def on_activate(self, _app):
        dialog = Adw.MessageDialog(heading="macshell needs your password",
                                   body="Installing into /usr/local/bin needs administrator rights.\n\n" + self.prompt)
        entry = Gtk.PasswordEntry(show_peek_icon=True, activates_default=True)
        dialog.set_extra_child(entry)
        dialog.add_response("cancel", "Cancel")
        dialog.add_response("ok", "Continue")
        dialog.set_response_appearance("ok", Adw.ResponseAppearance.SUGGESTED)
        dialog.set_default_response("ok")
        dialog.set_close_response("cancel")
        dialog.connect("response", self.on_response, entry)
        self.hold()
        dialog.present()
        entry.grab_focus()

    def on_response(self, _dialog, response, entry):
        if response == "ok":
            sys.stdout.write(entry.get_text() + "\n")
            sys.stdout.flush()
            self.answer = 0
        else:
            self.answer = 1
        self.release()
        self.quit()


def main():
    if sys.argv[1:2] == ["--askpass"]:
        app = Askpass(" ".join(sys.argv[2:]))
        app.run([sys.argv[0]])
        sys.exit(app.answer or 1)
    InstallerApp().run([sys.argv[0]])


if __name__ == "__main__":
    main()
