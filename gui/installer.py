#!/usr/bin/env python3
"""macshell installer: a GTK 4 window around install.sh, by Rafael Nuansa.

Run it from the app menu entry (through install-gui.sh), or directly.
`installer.py --askpass PROMPT` is the password dialog that sudo calls (see askpass.sh).
"""
import io
import json
import os
import re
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
HELLO_GLYPHS = os.path.join(HERE, "hello-glyphs.json")
LOG = os.path.join(os.environ.get("XDG_CACHE_HOME", os.path.expanduser("~/.cache")), "macshell-install.log")
APP_ID = "io.github.rafaelnuansa.macshell.Installer"
VERSION = "0.1.0"

CSS = """
.hero-title { font-size: 30pt; font-weight: 800; letter-spacing: -0.02em; }
.hero-sub { opacity: 0.7; }
.credit { font-size: 9pt; opacity: 0.55; letter-spacing: 0.04em; }
.log { font-family: monospace; font-size: 9pt; }
window.setup { background-color: #17171c; }
.dot { min-width: 8px; min-height: 8px; border-radius: 4px; background: rgba(255, 255, 255, 0.28); }
.dot.active { min-width: 22px; background: rgba(255, 255, 255, 0.95); }
.info { color: rgba(255, 255, 255, 0.7); }
.preview { border-radius: 18px; min-width: 200px; min-height: 124px; }
.pv-light { background: linear-gradient(160deg, #9fc8f5, #5b9be8); }
.pv-dark { background: linear-gradient(160deg, #23364f, #101a2b); }
.pv-win { background: #fbfbfd; border-radius: 9px; margin: 28px 22px 0 22px; min-height: 76px; }
.pv-win.dark { background: #2a2a2d; }
.pv-line { background: #9a9ea6; border-radius: 3px; min-height: 6px; margin: 12px 12px 0 12px; }
.pv-line.dim { background: #d5d8de; min-height: 6px; margin: 8px 12px 0 12px; }
.pv-line.dark { background: #4b4b50; }
.pick { border-radius: 22px; padding: 6px; }
.pick.selected { box-shadow: 0 0 0 3px #ffffff; }
.swatch { min-width: 40px; min-height: 40px; padding: 0; border-radius: 999px; }
.swatch.selected { box-shadow: 0 0 0 3px #17171c, 0 0 0 5px #ffffff; }
.sw-theme { background: linear-gradient(135deg, #0a84ff, #bf5af2, #ff375f); }
.sw-blue { background: #0a84ff; }
.sw-purple { background: #bf5af2; }
.sw-pink { background: #ff375f; }
.sw-red { background: #ff453a; }
.sw-orange { background: #ff9f0a; }
.sw-yellow { background: #ffd60a; }
.sw-green { background: #30d158; }
.sw-graphite { background: #8e8e93; }
"""

# Appearance and accent choices, named as macshell's own settings name them.
APPEARANCES = [("light", "Light"), ("dark", "Dark"), ("auto", "Auto")]
ACCENTS = [("theme", "Automatic"), ("blue", "Blue"), ("purple", "Purple"), ("pink", "Pink"),
           ("red", "Red"), ("orange", "Orange"), ("yellow", "Yellow"), ("green", "Green"), ("graphite", "Graphite")]

# The pages after the greetings, in order: the dots at the bottom follow them.
ORDER = ["welcome", "appearance", "accent", "choose", "confirm", "progress", "done"]


def logo(size):
    """The macshell logo at a fixed size, or a stock icon when the file is missing."""
    if os.path.exists(LOGO):
        img = Gtk.Image.new_from_file(LOGO)
    else:
        img = Gtk.Image.new_from_icon_name("applications-system-symbolic")
    img.set_pixel_size(size)
    img.set_halign(Gtk.Align.CENTER)
    return img


def desktop_backdrop():
    """The desktop as it is right now, blurred, kept in memory only (never written to disk).
    None when grim or PIL is missing; the window then uses a plain dark background."""
    try:
        from PIL import Image, ImageFilter
        shot = subprocess.run(["grim", "-t", "png", "-"], capture_output=True, timeout=5, check=True).stdout
        img = Image.open(io.BytesIO(shot)).convert("RGB")
    except (ImportError, OSError, subprocess.SubprocessError):
        return None
    img.thumbnail((1920, 1080))
    buf = io.BytesIO()
    img.filter(ImageFilter.GaussianBlur(24)).save(buf, "PNG")
    return buf.getvalue()


TOKEN = re.compile(r"[MLQCZ]|-?\d*\.?\d+(?:e-?\d+)?")


def draw_path(cr, d):
    """Draws an SVG path (M, L, Q, C, Z) with cairo."""
    tokens = TOKEN.findall(d)
    i = 0
    cmd = "M"
    cur = start = (0.0, 0.0)

    def nums(n):
        nonlocal i
        vals = [float(v) for v in tokens[i:i + n]]
        i += n
        return vals

    while i < len(tokens):
        if tokens[i].isalpha():
            cmd = tokens[i]
            i += 1
            if cmd == "Z":
                cr.close_path()
                cur = start
                continue
        if cmd == "M":
            cur = start = tuple(nums(2))
            cr.move_to(*cur)
            cmd = "L"
        elif cmd == "L":
            cur = tuple(nums(2))
            cr.line_to(*cur)
        elif cmd == "Q":
            qx, qy, x, y = nums(4)
            c1 = (cur[0] + 2 / 3 * (qx - cur[0]), cur[1] + 2 / 3 * (qy - cur[1]))
            c2 = (x + 2 / 3 * (qx - x), y + 2 / 3 * (qy - y))
            cr.curve_to(*c1, *c2, x, y)
            cur = (x, y)
        elif cmd == "C":
            x1, y1, x2, y2, x, y = nums(6)
            cr.curve_to(x1, y1, x2, y2, x, y)
            cur = (x, y)
        else:
            i += 1


def draw_hello(cr, width, height, glyphs, viewbox, written):
    """Draws the word letter by letter: each one is revealed from its left edge as it is written."""
    vx, vy, vw, vh = viewbox
    scale = min(width / vw, height / vh)
    cr.translate((width - vw * scale) / 2, (height - vh * scale) / 2)
    cr.scale(scale, scale)
    cr.translate(-vx, -vy)
    cr.set_source_rgb(1, 1, 1)
    for i, glyph in enumerate(glyphs):
        part = min(max(written - i, 0.0), 1.0)
        if part <= 0:
            continue
        cr.save()
        if part < 1:
            left = glyph["x0"] - 30
            cr.rectangle(left, vy - 200, (glyph["x1"] - glyph["x0"] + 60) * part, vh + 400)
            cr.clip()
        draw_path(cr, glyph["d"])
        cr.fill()
        cr.restore()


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


def save_look(appearance, accent):
    """Writes the chosen look into macshell's settings, keeping everything else in the file."""
    state = os.environ.get("XDG_STATE_HOME", os.path.expanduser("~/.local/state"))
    path = os.path.join(state, "macshell", "settings.json")
    try:
        with open(path, encoding="utf-8") as f:
            data = json.load(f)
    except (OSError, ValueError):
        data = {}
    if not isinstance(data, dict):
        data = {}
    look = data.get("look") if isinstance(data.get("look"), dict) else {}
    look["light"] = appearance == "light"
    look["auto"] = appearance == "auto"
    look["accent"] = accent
    data["look"] = look
    os.makedirs(os.path.dirname(path), exist_ok=True)
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(data, f, ensure_ascii=False, indent=2)
    os.replace(tmp, path)


class Installer(Adw.ApplicationWindow):
    def __init__(self, app, backdrop=None):
        super().__init__(application=app, title="macshell installer", default_width=1024, default_height=720)
        self.add_css_class("setup")
        self.action = "install"
        self.appearance = "dark"
        self.accent = "theme"
        self.running = False
        self.status = 0

        self.stack = Gtk.Stack(transition_type=Gtk.StackTransitionType.SLIDE_LEFT_RIGHT, transition_duration=250)
        self.stack.add_named(self.hello_page(), "hello")
        self.stack.add_named(self.welcome_page(), "welcome")
        self.stack.add_named(self.appearance_page(), "appearance")
        self.stack.add_named(self.accent_page(), "accent")
        self.stack.add_named(self.choose_page(), "choose")
        self.stack.add_named(self.confirm_page(), "confirm")
        self.stack.add_named(self.progress_page(), "progress")
        self.stack.add_named(self.done_page(), "done")
        self.stack.set_visible_child_name("hello")
        self.hello_done = False
        self.hello_timer = 0
        self.anims = []
        GLib.idle_add(self.play_hello)

        # Like the macOS setup assistant: the whole screen, page dots at the bottom,
        # and a small info button in the corner.
        self.dots = Gtk.Box(spacing=8, halign=Gtk.Align.CENTER, valign=Gtk.Align.END, margin_bottom=28)
        self.dot_items = []
        for _ in ORDER:
            dot = Gtk.Box(valign=Gtk.Align.CENTER)
            dot.add_css_class("dot")
            self.dots.append(dot)
            self.dot_items.append(dot)
        about = Gtk.Button(icon_name="help-about-symbolic", tooltip_text="About macshell",
                           halign=Gtk.Align.END, valign=Gtk.Align.START, margin_top=14, margin_end=14)
        about.add_css_class("flat")
        about.set_can_focus(False)
        about.add_css_class("info")
        about.connect("clicked", self.show_about)

        self.dots.set_visible(False)  # the greetings have no dots
        # The blurred background sits under everything else.
        background = Gtk.Picture(content_fit=Gtk.ContentFit.COVER)
        if backdrop:
            background.set_paintable(Gdk.Texture.new_from_bytes(GLib.Bytes.new(backdrop)))
        overlay = Gtk.Overlay(child=background)
        overlay.add_overlay(self.stack)
        overlay.add_overlay(self.dots)
        overlay.add_overlay(about)
        self.set_content(overlay)
        self.set_decorated(False)
        self.fullscreen()
        self.connect("close-request", self.on_close)
        keys = Gtk.EventControllerKey()
        keys.connect("key-pressed", self.on_key)
        self.add_controller(keys)

    # Pages

    def hello_page(self):
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, valign=Gtk.Align.CENTER, halign=Gtk.Align.CENTER)
        with open(HELLO_GLYPHS, encoding="utf-8") as f:
            data = json.load(f)
        self.glyphs = data["glyphs"]
        self.viewbox = data["viewBox"]
        self.written = 0.0
        # "Hello" in a joined script, written letter by letter (see LICENSE-dancing-script.txt).
        self.hello = Gtk.DrawingArea(content_width=380, content_height=178)
        self.hello.set_draw_func(lambda _a, cr, w, h: draw_hello(cr, w, h, self.glyphs, self.viewbox, self.written))
        box.append(self.hello)
        # A click skips the greeting.
        click = Gtk.GestureClick()
        click.connect("pressed", lambda *_: self.finish_hello())
        box.add_controller(click)
        box.set_hexpand(True)
        box.set_vexpand(True)
        return box

    def set_written(self, value):
        self.written = value
        self.hello.queue_draw()

    def tween(self, duration, start, end, apply, done=None):
        """Animates a value from start to end, calling apply(value) on each frame."""
        target = Adw.CallbackAnimationTarget.new(apply)
        anim = Adw.TimedAnimation(widget=self, value_from=start, value_to=end, duration=duration, target=target)
        anim.set_easing(Adw.Easing.EASE_OUT_CUBIC)
        if done:
            anim.connect("done", lambda *_: done())
        self.anims.append(anim)  # keep it alive until it has run
        anim.play()

    def play_hello(self):
        # Written out letter by letter, held for a moment, then faded out, like the macOS setup greeting.
        self.tween(2600, 0, len(self.glyphs), self.set_written)
        self.hello_timer = GLib.timeout_add(3600, self.fade_out_hello)
        return False

    def fade_out_hello(self):
        self.hello_timer = 0
        if not self.hello_done:
            self.tween(700, 1, 0, lambda v: self.hello.set_opacity(v), self.finish_hello)
        return False

    def finish_hello(self):
        if self.hello_done:
            return
        self.hello_done = True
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
        go.connect("clicked", lambda *_: self.show("appearance"))
        box.append(go)
        return box

    def appearance_page(self):
        box = column()
        box.append(label("Choose your look", ["title-2"]))
        box.append(label("You can change this later in macshell's settings.", ["dim-label"]))
        row = Gtk.Box(spacing=18, halign=Gtk.Align.CENTER, margin_top=6)
        self.look_cards = {}
        for value, title in APPEARANCES:
            card = Gtk.Button(has_frame=False)
            card.add_css_class("pick")
            card.set_child(self.card_content(value, title))
            card.connect("clicked", lambda _b, v=value: self.set_appearance(v))
            self.look_cards[value] = card
            row.append(card)
        box.append(row)
        self.set_appearance(self.appearance)
        buttons = Gtk.Box(spacing=12, halign=Gtk.Align.END, margin_top=12)
        back = Gtk.Button(label="Back")
        back.connect("clicked", lambda *_: self.show("welcome"))
        nxt = Gtk.Button(label="Continue")
        nxt.add_css_class("suggested-action")
        nxt.add_css_class("pill")
        nxt.connect("clicked", lambda *_: self.show("accent"))
        buttons.append(back)
        buttons.append(nxt)
        box.append(buttons)
        return self.scroll(box)

    def card_content(self, value, title):
        """A small preview of the desktop in that appearance, with its name under it."""
        col = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10)
        preview = Gtk.Box(halign=Gtk.Align.CENTER)
        preview.add_css_class("preview")
        if value == "auto":
            halves = [("pv-light", False), ("pv-dark", True)]
            preview.set_homogeneous(True)
            for css, dark in halves:
                half = Gtk.Box()
                half.add_css_class(css)
                half.set_hexpand(True)
                preview.append(half)
            win = self.preview_window(dark=False)
            overlay = Gtk.Overlay(child=preview)
            overlay.add_overlay(win)
            col.append(overlay)
        else:
            preview.add_css_class("pv-dark" if value == "dark" else "pv-light")
            overlay = Gtk.Overlay(child=preview)
            overlay.add_overlay(self.preview_window(dark=value == "dark"))
            col.append(overlay)
        col.append(label(title, [], xalign=0.5))
        return col

    def preview_window(self, dark):
        win = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, valign=Gtk.Align.START)
        win.add_css_class("pv-win")
        if dark:
            win.add_css_class("dark")
        win.set_size_request(200, 124)
        for css in (["pv-line"], ["pv-line", "dim"], ["pv-line", "dim"]):
            line = Gtk.Box()
            for c in css + (["dark"] if dark else []):
                line.add_css_class(c)
            win.append(line)
        return win

    def set_appearance(self, value):
        self.appearance = value
        for key, card in self.look_cards.items():
            if key == value:
                card.add_css_class("selected")
            else:
                card.remove_css_class("selected")

    def accent_page(self):
        box = column()
        box.append(label("Accent colour", ["title-2"]))
        box.append(label("Used for buttons, selections and highlights.", ["dim-label"]))
        grid = Gtk.FlowBox(max_children_per_line=5, selection_mode=Gtk.SelectionMode.NONE,
                           homogeneous=True, column_spacing=14, row_spacing=14, halign=Gtk.Align.CENTER, margin_top=8)
        self.accent_swatches = {}
        for value, title in ACCENTS:
            sw = Gtk.Button(has_frame=False, tooltip_text=title)
            sw.add_css_class("swatch")
            sw.add_css_class("sw-" + value)
            sw.connect("clicked", lambda _b, v=value: self.set_accent(v))
            self.accent_swatches[value] = sw
            grid.append(sw)
        box.append(grid)
        self.set_accent(self.accent)
        buttons = Gtk.Box(spacing=12, halign=Gtk.Align.END, margin_top=12)
        back = Gtk.Button(label="Back")
        back.connect("clicked", lambda *_: self.show("appearance"))
        nxt = Gtk.Button(label="Continue")
        nxt.add_css_class("suggested-action")
        nxt.add_css_class("pill")
        nxt.connect("clicked", lambda *_: self.show("choose"))
        buttons.append(back)
        buttons.append(nxt)
        box.append(buttons)
        return self.scroll(box)

    def set_accent(self, value):
        self.accent = value
        for key, sw in self.accent_swatches.items():
            if key == value:
                sw.add_css_class("selected")
            else:
                sw.remove_css_class("selected")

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
        clamp = Adw.Clamp(maximum_size=560, child=child, valign=Gtk.Align.CENTER)
        return Gtk.ScrolledWindow(child=clamp, hscrollbar_policy=Gtk.PolicyType.NEVER, vexpand=True)

    def on_key(self, _ctrl, keyval, _code, _state):
        if keyval == Gdk.KEY_Escape and not self.running:
            self.close()
            return True
        return False

    # Flow

    def show(self, name):
        if name == "confirm":
            self.fill_confirm()
        self.stack.set_visible_child_name(name)
        self.dots.set_visible(name in ORDER)
        for i, dot in enumerate(self.dot_items):
            if name == ORDER[i]:
                dot.add_css_class("active")
            else:
                dot.remove_css_class("active")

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
            look = dict(APPEARANCES)[self.appearance]
            accent = dict(ACCENTS)[self.accent]
            steps.append(("Look", f"{look} appearance, {accent.lower()} accent"))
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
        if self.action == "install":
            save_look(self.appearance, self.accent)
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
        # The setup screen is dark on purpose, like the macOS setup assistant.
        Adw.StyleManager.get_default().set_color_scheme(Adw.ColorScheme.FORCE_DARK)

    def on_activate(self, _app):
        win = self.get_active_window() or Installer(self, desktop_backdrop())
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
