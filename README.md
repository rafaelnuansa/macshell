# macshell

A light, macOS-style desktop shell for the [niri](https://github.com/YaLTeR/niri) Wayland compositor.

macshell is one Rust binary that draws everything itself on the CPU. There is no GTK, Qt or GPU
toolkit involved. It adds a menu bar, a dock, notifications, a control center, workspaces,
Spotlight-style search, notes, a clipboard history and more, all in the look and feel of macOS.

Goals, in order: it works, it looks and feels like macOS, it is light on RAM and CPU, and the code stays short and clear.

## Features

- **Menu bar** with a logo menu (settings, updates, power), the active app's menus, a system
  monitor, workspaces, app icons from the tray, AI usage limits, battery, Wi-Fi, Bluetooth,
  control center and clock. Every item is a plugin that can be moved or switched off.
- **Dock** that can be shown or hidden.
- **Control Center** for Wi-Fi, sound, brightness and other switches.
- **Notifications** with several styles, corner, opacity and a preview.
- **Spotlight** for apps, files and clipboard history.
- **Workspaces overview**, window switcher and scratchpad.
- **Notes**, a **color picker**, screenshots and a **Keep Awake** / **Night Shift** toggle.
- **Wallpaper** and appearance settings, with light and dark themes.
- **Styles** (macOS, Windows, GNOME, KDE Plasma, Material and more) that other apps follow: the
  title bars of GTK apps, their buttons, font and accent colour. Switch it off under App Themes
  and everything is as it was.
- **Lock screen** and an optional **login screen** (greetd).
- **Desktop** with the files of `~/Desktop`, apps and widgets. Right click it for New Folder,
  **Clean Up** and **Sort By** (snap to grid, name, kind, date modified), which keeps everything
  arranged by itself.
- **Desktop characters** that wave, jump and talk.
- **Plugins**: small scripts in `~/.config/macshell` that print text for the bar.

## Requirements

- niri, running as a Wayland session
- Rust and Cargo (edition 2024, so a recent stable toolchain)
- `sudo`, to install the binary into `/usr/local/bin`
- `jq`, for the AI usage providers
- `alacritty`, if you want the terminal keybinding from the default config (optional)

## Install

### Online (one command)

```sh
curl -fsSL https://raw.githubusercontent.com/rafaelnuansa/macshell/main/get.sh | sh
```

This downloads macshell to `~/.local/src/macshell` (or updates it) and starts the installer.
It asks its questions in the terminal. Want to read the script first? Download it, check it, then run it:

```sh
curl -fsSLO https://raw.githubusercontent.com/rafaelnuansa/macshell/main/get.sh
less get.sh
sh get.sh
```

### From a clone

```sh
git clone https://github.com/rafaelnuansa/macshell.git
cd macshell
./install.sh
```

### The installer

It checks your system (Rust 1.85+, systemd, niri, jq), explains what it will do, asks before it
changes anything, and shows a clear summary at the end. It asks for your sudo password once,
before the long build.

| Option | What it does |
| --- | --- |
| `./install.sh` | Install, or update an installed copy |
| `./install.sh --greeter` | Also make macshell the login screen |
| `./install.sh --no-start` | Install without starting it or enabling it at login |
| `./install.sh --uninstall` | Remove the program and its service; your settings stay |
| `./install.sh --yes` | Answer yes to every question (for scripts) |
| `./install.sh --dry-run` | Show every step without changing anything |

Config files that already exist in `~/.config/niri/macshell/` are never overwritten, so your
changes are kept when you update. Run `./install.sh` again to update the shell.

### Login screen (optional)

```sh
./install.sh --greeter
```

This makes macshell the login screen through greetd. It needs root and a `greeter` user. To undo
it, copy the backup that the script names back to `/etc/greetd/config.toml`.

## Using it

The niri config includes `~/.config/niri/macshell/keys.kdl`, which binds the main keys:

| Key | Action |
| --- | --- |
| `Mod+Space` | Spotlight |
| `Mod+V` | Clipboard history |
| `Mod+O` or `Mod+Tab` | Workspace overview |
| `Mod+A` | Control Center |
| `Mod+D` | Notification Center |
| `Mod+N` | Notes |
| `Mod+S` | Scratchpad |
| `Mod+X` | Logo menu |
| `Mod+Comma` | Settings |
| `Mod+Y` | Wallpaper settings |
| `Mod+Alt+D` | Show or hide the dock |
| `Mod+Alt+L` | Lock screen |
| `Mod+Shift+Slash` | Keyboard shortcuts |

The shell is also controlled from the command line, for example:

```sh
macshell spotlight toggle
macshell controlCenter toggle
macshell settings open wallpaper
macshell look style gnome           # or macos, fluent, plasma, material, omarchy, ...
macshell desktop cleanUp            # once
macshell desktop arrange grid       # always; or none, name, kind, date
macshell desktop newFolder
```

## Project layout

```
src/            the shell: one file per part (bar, dock, spotlight, ...), plus the core
  ui.rs         what a view draws with
  app.rs        App, popups, timers, threads and settings
  gfx.rs        drawing with tiny-skia and cosmic-text
  settings/     the Settings window
  shot/         screenshot tool
greeter/        login screen setup (greetd and niri config)
niri/           niri config files and the systemd user service
providers/      scripts that read AI usage limits (Claude, Copilot, OpenCode, ...)
plugins/        example bar plugins
assets/         fonts and icons; run build-icons.sh after adding a new icon name
test/           a virtual desktop for testing without touching your session
```

Settings are stored under `~/.local/state/macshell/settings.json`.

## Development

Read [GUIDE.md](GUIDE.md) first. It explains how a part is written: state, views, popups,
settings and IPC.

To test without touching your real session, run the virtual desktop scripts in `test/`:

```sh
cargo build
test/up /tmp/ms-test     # start a virtual desktop (niri + macshell) in that folder
test/re /tmp/ms-test     # restart the shell after a build
test/g  /tmp/ms-test shot   # take a screenshot
test/down /tmp/ms-test   # stop it
```

## Contributing

Issues and pull requests are welcome. Keep the code short, keep the section and key names of
the settings file stable, and keep light and dark themes both looking right.

## License

MIT. See [LICENSE](LICENSE). The scripts in `providers/` carry their own MIT license in
[providers/LICENSE](providers/LICENSE).
