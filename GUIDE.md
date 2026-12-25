# macshell in Rust: how to write a part

A light macOS-like shell for niri: one binary, CPU drawn, no GTK/Qt/GPU. It replaces the QML
shell in `~/.config/macshell` (QML dir below), which is the reference for look and behaviour.
Goals, in order: works, looks and feels like macOS, light on RAM and CPU, short clear code.

- **Core, read first:** `src/ui.rs` (what a view draws with), `src/app.rs` (App, Spec, popups,
  timers, threads, settings), `src/gfx.rs`, `src/menu.rs`, `src/dbus.rs`, `src/niri.rs`,
  `src/sys.rs`, `src/ipc.rs`. Good examples: `src/spaces.rs`, `src/menu.rs`, `src/bar.rs`, `src/dock.rs`.
- A part is one file `src/NAME.rs` with `State` (Default), `start`, maybe `ipc` and `bar_item`.
  All state is `app.s.NAME`. Views are functions run for each frame: draw, and register areas
  (`ui.click`, `ui.on`, `ui.scroll`, `ui.enter`). Later areas lie on top of earlier ones.
- `ui.resize(w, h)` makes a window fit its content. Leave ~26 px around a panel for its
  shadow, and use `ui.input_only` so that margin does not take clicks.
- Views only read state and draw. No blocking work and no process start in a view.
- `app.redraw("name")` after state changed. Nothing draws by itself: no change, no CPU use.
- Animate with `Tween` + `ui.tween`, which asks for further frames itself. Respect `ui.th.calm`.
- Blocking work goes in a thread: `app.bg(work, done)`, `app.tx.send(|app| ...)`, `dbus::watch`.
  No polling where an event exists. No timers while nothing is visible.
- Popups: `app.open_popup(spec, dim, on_closed)`; it closes others and handles outside clicks.
  `app.popup()` is the open one's name. Escape is up to your key handler.
- Settings: `app.store.bool/num/str(section, key, default)`, `app.set(section, key, value)`.
  Keep the section and key names of the QML version, so the user's settings carry over.
- Keep the IPC commands (target, function, arguments) of the QML version exactly.
- Everything in the bar is a plugin: `plugins::all` lists them, `plugins::place` moves them. Their
  options go in `settings/shell.rs`, `options`. The Settings window takes the style of the theme (`ui.th.kit`).
- Layer names: the QML version's namespaces, e.g. Spec name "notifications" = "macshell:notifications".
- Icons: `ui.glyph(rect, "wifi", size, color)`, Material Symbols names, also `glyph_filled`. The
  font only holds glyphs named in the code: after using a new name run `assets/build-icons.sh`.
- Theme colours come from `ui.th`; both light and dark must look right. UI text is English.
  Font is SF Pro Display (automatic).
- Comments: only where the reason isn't obvious; short. No dead code, no unused options.
- New crates: only if really needed, small, and say so in the report.

## Rules
- Work only in your own worktree and only in your own files. If you need a change in a shared
  file (`app.rs`, `ui.rs`, `gfx.rs`, `main.rs`, `Cargo.toml`...), keep it minimal and list it in your report.
- Never touch the user's real session: no restart or kill of `macshell`/`quickshell`/`dms`/`niri`
  by name (`pkill quickshell` kills the user's desktop!), no writes to `~/.config` or
  `~/.local/state/macshell`, no sudo. No git push. Audio, brightness, Wi-Fi, Bluetooth and
  gsettings in the test desktop are the REAL ones: read freely, change only briefly and put
  back; never disconnect Wi-Fi, never change its state.
- Privacy: don't print Wi-Fi passwords, tokens, clipboard or notification content of the user.

## Testing (needed before you report)
`test/up DIR` starts a virtual desktop with its own D-Bus, state in `DIR/state`. Use your own DIR.
`cargo build` then `test/re DIR` restarts the shell in it (log: `DIR/log`).
`test/m DIR TARGET FN ARGS` = IPC. `test/x DIR CMD` runs a command inside (`wtype` types keys,
`niri msg ...`, `notify-send`). `test/p DIR m X Y c` moves and clicks a mouse (see the file).
`test/g DIR NAME` takes a screenshot; look at it with the read tool in a LATER step than the
one that made it (never in the same parallel batch, it would be stale). `test/down DIR` stops it.
Compare with the QML source and check: looks, hover, click, keyboard, Escape, close on outside
click, light mode, reopen, no CPU use when idle (`/proc/PID/stat`), nothing in `DIR/log`.
Stop your virtual desktop at the end. Commit your work in your worktree branch.

Report: what works (tested how), what doesn't, shared files changed, anything left out.
