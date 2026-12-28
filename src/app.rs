//! The Wayland side: outputs, windows, buffers, pointer and keyboard, timers and jobs.
use crate::{gfx::*, store::Store, ui::*};
use serde_json::Value;
use smithay_client_toolkit::{
    background_effect::{BackgroundEffectHandler, BackgroundEffectState},
    compositor::{CompositorHandler, CompositorState, FrameCallbackData, Region, SurfaceData},
    delegate_registry,
    dispatch2::Dispatch2,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::{EventLoop, LoopHandle, RegistrationToken, channel, timer::{TimeoutAction, Timer}},
        calloop_wayland_source::WaylandSource,
        client::{Connection, Proxy, QueueHandle, globals::registry_queue_init, protocol::{wl_buffer, wl_keyboard, wl_output, wl_pointer, wl_region, wl_seat, wl_shm, wl_surface}},
        protocols::{
            ext::background_effect::v1::client::ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
            wp::{
                fractional_scale::v1::client::{wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1, wp_fractional_scale_v1::{self, WpFractionalScaleV1}},
                idle_inhibit::zv1::client::{zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1, zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1},
                viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
            },
        },
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keymap, Keysym, Modifiers, RawModifiers},
        pointer::{CursorIcon, PointerEvent, PointerEventKind, PointerHandler, ThemeSpec, ThemedPointer},
    },
    session_lock::{SessionLock, SessionLockHandler, SessionLockState, SessionLockSurface, SessionLockSurfaceConfigure},
    shell::{
        WaylandSurface,
        wlr_layer::{Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure},
        xdg::{XdgShell, window::{Window, WindowConfigure, WindowDecorations, WindowHandler}},
    },
    shm::{Shm, ShmHandler, raw::RawPool},
};
pub use smithay_client_toolkit::reexports::protocols::xdg::shell::client::xdg_toplevel::ResizeEdge;
use std::time::{Duration, Instant};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1, zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1};

pub type Job = Box<dyn FnOnce(&mut App) + Send>;
#[derive(Clone)]
pub struct Tx(channel::Sender<Job>);
impl Tx {
    /// Runs on the main thread. False once the shell is gone.
    pub fn send(&self, f: impl FnOnce(&mut App) + Send + 'static) -> bool {
        self.0.send(Box::new(f)).is_ok()
    }
}

pub type View = fn(&mut App, &mut Ui);
pub type OnKey = fn(&mut App, u32, &Key);

/// What a window should be. Start from `Spec::layer` or `Spec::window`.
#[derive(Clone)]
pub struct Spec {
    pub name: &'static str, // layer namespace "macshell:NAME", and for `redraw`
    pub output: String,     // empty: the focused one
    pub view: View,
    pub key: Option<OnKey>,
    /// Modifiers changed while it has the keyboard
    pub mods: Option<fn(&mut App, u32, Modifiers)>,
    pub layer: Layer,
    pub anchor: Anchor,
    pub size: (u32, u32), // 0: as wide or high as the output (needs both anchors)
    pub margin: (i32, i32, i32, i32),
    pub zone: i32, // exclusive zone; -1 ignores the bar
    pub keyboard: KeyboardInteractivity,
    /// One plain colour instead of a view; costs a single pixel
    pub solid: Option<Col>,
    /// Fades out when closed (ms)
    pub fade: u64,
    /// Slides in from the right (1) or left (-1) edge
    pub from: f32,
    /// A free value for the view, `app.arg(ui.win)`
    pub arg: u64,
    pub title: Option<String>,
    pub min: (u32, u32),
    pub lock: bool,
}
impl Spec {
    pub fn layer(name: &'static str, output: &str, view: View) -> Spec {
        Spec { name, output: output.into(), view, key: None, mods: None, layer: Layer::Overlay, anchor: Anchor::TOP | Anchor::LEFT, size: (1, 1), margin: (0, 0, 0, 0), zone: -1, keyboard: KeyboardInteractivity::None, solid: None, fade: 0, from: 0., arg: 0, title: None, min: (0, 0), lock: false }
    }
    /// A normal window with its own title bar
    pub fn window(name: &'static str, title: &str, size: (u32, u32), min: (u32, u32), view: View) -> Spec {
        Spec { title: Some(title.into()), size, min, ..Spec::layer(name, "", view) }
    }
    /// Has the keyboard while it is open
    pub fn keys(self, key: OnKey) -> Spec {
        Spec { key: Some(key), keyboard: KeyboardInteractivity::Exclusive, ..self }
    }
}

enum Role {
    Layer(LayerSurface),
    Window(Window),
    Lock(SessionLockSurface),
}
struct Buf {
    pool: RawPool,
    buffer: wl_buffer::WlBuffer,
    size: (u32, u32),
    id: u32,
    busy: bool,
}
pub struct Win {
    pub id: u32,
    pub spec: Spec,
    pub w: u32,
    pub h: u32,
    pub scale: f32,
    pub focused: bool,
    pub opened: Instant,
    role: Role,
    surface: wl_surface::WlSurface,
    viewport: Option<WpViewport>,
    _fraction: Option<WpFractionalScaleV1>,
    effect: Option<ExtBackgroundEffectSurfaceV1>,
    ready: bool,
    dirty: bool,
    waiting: bool, // for a frame callback
    /// Only this box changed since the last frame
    part: Option<R>,
    /// Drawn in parts just now: the last frame is kept for the rest
    live: bool,
    closing: Option<Tween>,
    bufs: Vec<Buf>,
    hits: Vec<Hit>,
    mouse: Option<(f32, f32)>,
    down: Option<(f32, f32)>,
    under: Vec<usize>,
    grabbed: Option<(R, Option<Act>)>,
    entered: Option<(R, Enter)>,
    blur: Vec<(R, f32)>,
    input: Option<Vec<R>>,
}
impl Win {
    pub fn surface(&self) -> &wl_surface::WlSurface {
        &self.surface
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    /// Another one after unplugging and plugging in again
    pub id: u32,
    pub name: String,
    pub w: i32,
    pub h: i32,
}

/// One popup at a time: opening another closes it, and so does a click outside.
struct Popup {
    name: &'static str,
    wins: Vec<u32>,
    closed: Option<fn(&mut App)>,
}

pub struct Wl {
    pub conn: Connection,
    pub qh: QueueHandle<App>,
    pub registry: RegistryState,
    pub seats: SeatState,
    pub outputs: OutputState,
    pub compositor: CompositorState,
    pub shm: Shm,
    pub locks: SessionLockState,
    pub lock: Option<SessionLock>,
    layers: LayerShell,
    xdg: Option<XdgShell>,
    effects: BackgroundEffectState,
    viewporter: Option<WpViewporter>,
    fractions: Option<WpFractionalScaleManagerV1>,
    idle: Option<ZwpIdleInhibitManagerV1>,
    typing: Option<ZwpVirtualKeyboardManagerV1>,
    inhibitor: Option<ZwpIdleInhibitorV1>,
    pointer: Option<ThemedPointer>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pub seat: Option<wl_seat::WlSeat>,
    serial: u32,
    pub mods: Modifiers,
    cursor: CursorIcon,
}

pub struct App {
    pub wl: Wl,
    pub lp: LoopHandle<'static, App>,
    pub tx: Tx,
    pub store: Store,
    pub theme: Theme,
    pub wins: Vec<Win>,
    pub outs: Vec<Output>,
    pub exit: bool,
    /// Running as the login screen
    pub greeter: bool,
    gfx: Option<Box<Gfx>>,
    next: u32,
    popup: Option<Popup>,
    saving: Option<RegistrationToken>,
    glide: Option<Glide>,
    pub s: crate::State,
}

/// Starts a program and forgets about it.
pub fn run<S: AsRef<std::ffi::OsStr>>(args: &[S]) {
    use std::process::*;
    match Command::new(&args[0]).args(&args[1..]).stdin(Stdio::null()).stdout(Stdio::null()).spawn() {
        Ok(mut c) => {
            let _ = std::thread::Builder::new().stack_size(64 << 10).spawn(move || c.wait());
        }
        Err(e) => eprintln!("{}: {e}", args[0].as_ref().to_string_lossy()),
    }
}
/// Runs a program and waits for its output; for use off the main thread.
pub fn output(args: &[&str]) -> (String, bool) {
    match std::process::Command::new(args[0]).args(&args[1..]).stdin(std::process::Stdio::null()).output() {
        Ok(o) => (String::from_utf8_lossy(&o.stdout).into(), o.status.success()),
        Err(e) => (e.to_string(), false),
    }
}

impl App {
    // ---- windows
    pub fn open(&mut self, mut spec: Spec) -> u32 {
        self.next += 1;
        let id = self.next;
        if spec.output.is_empty() {
            spec.output = self.focused_output();
        }
        let qh = self.wl.qh.clone();
        let surface = self.wl.compositor.create_surface(&qh);
        let output = self.wl_output(&spec.output);
        let role = if spec.lock {
            let (Some(lock), Some(o)) = (&self.wl.lock, &output) else { return 0 };
            Role::Lock(lock.create_lock_surface(surface.clone(), o, &qh))
        } else if let Some(title) = &spec.title {
            let Some(xdg) = &self.wl.xdg else { return 0 };
            let w = xdg.create_window(surface.clone(), WindowDecorations::RequestClient, &qh);
            w.set_title(title.clone());
            w.set_app_id("macshell");
            w.set_min_size(Some(spec.min));
            w.commit();
            Role::Window(w)
        } else {
            let l = self.wl.layers.create_layer_surface(&qh, surface.clone(), spec.layer, Some(format!("macshell:{}", spec.name)), output.as_ref());
            l.set_anchor(spec.anchor);
            l.set_size(spec.size.0, spec.size.1);
            l.set_exclusive_zone(spec.zone);
            let m = spec.margin;
            l.set_margin(m.0, m.1, m.2, m.3);
            l.set_keyboard_interactivity(spec.keyboard);
            Role::Layer(l)
        };
        let viewport = self.wl.viewporter.as_ref().map(|v| v.get_viewport(&surface, &qh, Quiet));
        let fraction = self.wl.fractions.as_ref().map(|f| f.get_fractional_scale(&surface, &qh, Scale(id)));
        let effect = self.wl.effects.get_background_effect(&surface, &qh).ok();
        if let Role::Layer(l) = &role {
            l.commit();
        }
        self.wins.push(Win { id, w: spec.size.0, h: spec.size.1, scale: 1., focused: false, opened: Instant::now(), role, surface, viewport, _fraction: fraction, effect, ready: false, dirty: true, waiting: false, part: None, live: false, closing: None, bufs: vec![], hits: vec![], mouse: None, down: None, under: vec![], grabbed: None, entered: None, blur: vec![], input: None, spec });
        id
    }
    /// One surface of the lock screen; `self.wl.lock` must be set
    pub fn open_lock(&mut self, output: &str, view: View, key: OnKey) -> u32 {
        self.open(Spec { lock: true, ..Spec::layer("lock", output, view).keys(key) })
    }
    pub fn close(&mut self, id: u32) {
        let calm = self.theme.calm;
        let Some(w) = self.win(id) else { return };
        if w.closing.is_some() {
            return;
        }
        if w.spec.fade > 0 && w.ready && !calm {
            w.closing = Some(Tween::new(1., 0., w.spec.fade, Ease::Linear));
            w.hits.clear();
            w.dirty = true;
            if let Role::Layer(l) = &w.role {
                l.set_keyboard_interactivity(KeyboardInteractivity::None);
            }
        } else {
            self.destroy(id);
        }
    }
    fn destroy(&mut self, id: u32) {
        if let Some(i) = self.wins.iter().position(|w| w.id == id) {
            let w = self.wins.remove(i);
            for b in &w.bufs {
                b.buffer.destroy();
            }
            if let Some(v) = &w.viewport {
                v.destroy();
            }
            if let Some(f) = &w._fraction {
                f.destroy();
            }
            if let Some(e) = &w.effect {
                e.destroy();
            }
            // `role` destroys the surface when dropped
            self.after(1500, App::tidy);
        }
    }
    /// Gives memory back once nothing is open: what the bar needs again is laid out in a moment.
    fn tidy(&mut self) {
        if self.popup.is_none() && !self.wins.iter().any(|w| matches!(w.role, Role::Window(_))) {
            self.gfx().text.forget();
            self.gfx().anims.clear();
        }
        unsafe { libc::malloc_trim(0) };
    }
    /// Not counting ones that are fading out
    pub fn win(&mut self, id: u32) -> Option<&mut Win> {
        self.wins.iter_mut().find(|w| w.id == id)
    }
    pub fn is_open(&self, id: u32) -> bool {
        self.wins.iter().any(|w| w.id == id && w.closing.is_none())
    }
    pub fn find(&self, name: &str) -> Option<u32> {
        self.wins.iter().find(|w| w.spec.name == name && w.closing.is_none()).map(|w| w.id)
    }
    /// Something closed is still on the screen, fading out.
    pub fn fading(&self) -> bool {
        self.wins.iter().any(|w| w.closing.is_some() && w.spec.name != "osd")
    }
    pub fn arg(&self, id: u32) -> u64 {
        self.wins.iter().find(|w| w.id == id).map_or(0, |w| w.spec.arg)
    }
    /// Draws all windows of this name again
    pub fn redraw(&mut self, name: &str) {
        self.wins.iter_mut().filter(|w| w.spec.name == name).for_each(|w| w.dirty = true);
    }
    /// Draws only this box of a window again, for what moves all the time
    pub fn redraw_part(&mut self, id: u32, b: R) {
        if let Some(w) = self.win(id) {
            (w.part, w.live) = (Some(b), true);
        }
    }
    pub fn redraw_win(&mut self, id: u32) {
        if let Some(w) = self.win(id) {
            w.dirty = true;
        }
    }
    /// All but the wallpaper, which reads its picture again for each frame
    pub fn redraw_all(&mut self) {
        self.wins.iter_mut().filter(|w| w.spec.solid.is_none() && w.spec.name != "wallpaper").for_each(|w| w.dirty = true);
    }
    /// Moves, resizes or restacks a layer window
    pub fn place(&mut self, id: u32, f: impl FnOnce(&mut Spec)) {
        if let Some(w) = self.win(id) {
            f(&mut w.spec);
            if let Role::Layer(l) = &w.role {
                let s = &w.spec;
                l.set_layer(s.layer);
                l.set_anchor(s.anchor);
                l.set_size(s.size.0, s.size.1);
                l.set_exclusive_zone(s.zone);
                l.set_margin(s.margin.0, s.margin.1, s.margin.2, s.margin.3);
                l.set_keyboard_interactivity(s.keyboard);
                if w.ready {
                    l.commit();
                }
            }
            w.dirty = true;
        }
    }
    /// Moves a normal window along with the pointer; call it from a press.
    pub fn drag_window(&mut self, id: u32) {
        let (serial, seat) = (self.wl.serial, self.wl.seat.clone());
        if let (Some(Win { role: Role::Window(w), .. }), Some(seat)) = (self.win(id), seat) {
            w.move_(&seat, serial);
        }
        if let Some(w) = self.win(id) {
            (w.down, w.grabbed) = (None, None);
        }
    }
    /// Resizes a normal window along with the pointer; call it from a press.
    pub fn resize_window(&mut self, id: u32, edge: ResizeEdge) {
        let (serial, seat) = (self.wl.serial, self.wl.seat.clone());
        if let (Some(w), Some(seat)) = (self.win(id), seat) {
            if let Role::Window(x) = &w.role {
                x.resize(&seat, serial, edge);
            }
            (w.down, w.grabbed) = (None, None);
        }
    }
    pub fn set_title(&mut self, id: u32, title: &str) {
        if let Some(Win { role: Role::Window(w), .. }) = self.win(id) {
            w.set_title(title);
        }
    }
    pub fn cursor(&mut self, c: CursorIcon) {
        if self.wl.cursor != c {
            self.wl.cursor = c;
            if let Some(p) = &self.wl.pointer {
                let _ = p.set_cursor(&self.wl.conn, c);
            }
        }
    }

    // ---- popups
    /// Opens a window that closes on Escape (its key handler decides) or a click elsewhere.
    /// `dim`: how dark the rest of the screen gets. `closed` runs whenever it ends.
    pub fn open_popup(&mut self, spec: Spec, dim: f32, closed: Option<fn(&mut App)>) -> u32 {
        self.close_popup();
        let name = spec.name;
        let mut wins = vec![];
        for o in self.outs.clone() {
            // Below the bar, so its menus can be switched while one is open
            wins.push(self.open(Spec { solid: Some(Col::BLACK.a(dim)), size: (0, 0), anchor: Anchor::all(), zone: if dim > 0. { -1 } else { 0 }, layer: spec.layer, ..Spec::layer("outside", &o.name, |_, _| {}) }));
        }
        let id = self.open(spec);
        wins.push(id);
        self.popup = Some(Popup { name, wins, closed });
        id
    }
    pub fn close_popup(&mut self) {
        if let Some(p) = self.popup.take() {
            for w in p.wins {
                self.close(w);
            }
            if let Some(f) = p.closed {
                f(self);
            }
        }
    }
    pub fn popup(&self) -> &'static str {
        self.popup.as_ref().map_or("", |p| p.name)
    }

    // ---- outputs
    pub fn focused_output(&self) -> String {
        let n = self.niri_focused_output();
        if self.outs.iter().any(|o| o.name == n) { n } else { self.outs.first().map_or(String::new(), |o| o.name.clone()) }
    }
    pub fn out(&self, name: &str) -> Output {
        self.outs.iter().find(|o| o.name == name).or(self.outs.first()).cloned().unwrap_or(Output { id: 0, name: String::new(), w: 1280, h: 720 })
    }
    pub fn wl_output(&self, name: &str) -> Option<wl_output::WlOutput> {
        self.wl.outputs.outputs().find(|o| self.wl.outputs.info(o).is_some_and(|i| i.name.as_deref() == Some(name)))
    }
    fn outputs_changed(&mut self) {
        let mut now: Vec<(i32, Output)> = self.wl.outputs.outputs().filter_map(|o| self.wl.outputs.info(&o)).filter_map(|i| {
            let (w, h) = i.logical_size?;
            Some((i.logical_position.unwrap_or_default().0, Output { id: i.id, name: i.name?, w, h }))
        }).collect();
        now.sort_by_key(|o| o.0);
        let now: Vec<Output> = now.into_iter().map(|o| o.1).collect();
        if now != self.outs {
            self.outs = now;
            crate::outputs_changed(self);
        }
    }

    // ---- time and threads
    pub fn after(&mut self, ms: u64, f: impl FnOnce(&mut App) + 'static) -> RegistrationToken {
        let mut f = Some(f);
        self.lp.insert_source(Timer::from_duration(Duration::from_millis(ms)), move |_, _, app: &mut App| {
            if let Some(f) = f.take() {
                f(app);
            }
            TimeoutAction::Drop
        }).unwrap()
    }
    pub fn cancel(&mut self, t: &mut Option<RegistrationToken>) {
        if let Some(t) = t.take() {
            self.lp.remove(t);
        }
    }
    /// Work off the main thread, and what to do with the result
    pub fn bg<T: Send + 'static>(&self, work: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(&mut App, T) + Send + 'static) {
        let tx = self.tx.clone();
        let _ = std::thread::Builder::new().spawn(move || {
            let v = work();
            tx.send(move |a| done(a, v));
        });
    }

    // ---- settings
    /// Changes a setting, saves it a moment later and draws everything again
    pub fn set(&mut self, section: &str, key: &str, value: Value) {
        self.store.put(section, key, value);
        if matches!(section, "look" | "windows") {
            let old = self.theme.kit;
            self.theme = theme(&self.store);
            if old != self.theme.kit {
                crate::skins::apply_font(self);
            }
        }
        crate::setting_changed(self, section);
        self.redraw_all();
        if self.saving.is_none() {
            self.saving = Some(self.after(300, |a| {
                a.saving = None;
                a.store.save();
            }));
        }
    }
    pub fn gfx(&mut self) -> &mut Gfx {
        self.gfx.as_mut().expect("not from inside a view: use ui.g there")
    }
    /// Keeps the screen on
    /// A keyboard that types what we say
    pub fn virtual_keyboard(&self) -> Option<ZwpVirtualKeyboardV1> {
        Some(self.wl.typing.as_ref()?.create_virtual_keyboard(self.wl.seat.as_ref()?, &self.wl.qh, Quiet))
    }
    pub fn inhibit_idle(&mut self, on: bool) {
        if let Some(i) = self.wl.inhibitor.take() {
            i.destroy();
        }
        if on {
            if let (Some(m), Some(w)) = (&self.wl.idle, self.wins.iter().find(|w| w.spec.name == "bar")) {
                self.wl.inhibitor = Some(m.create_inhibitor(&w.surface, &self.wl.qh, Quiet));
            }
        }
    }

    // ---- drawing
    fn draw_all(&mut self) {
        for _ in 0..4 {
            let ids: Vec<u32> = self.wins.iter().filter(|w| w.ready && (w.dirty || w.part.is_some()) && !w.waiting).map(|w| w.id).collect();
            if ids.is_empty() {
                break;
            }
            for id in ids {
                self.draw(id);
            }
        }
    }
    fn draw(&mut self, id: u32) {
        let Some(i) = self.wins.iter().position(|w| w.id == id) else { return };
        let now = Instant::now();
        if self.wins[i].closing.as_ref().is_some_and(|t| t.done(now)) {
            return self.destroy(id);
        }
        let (qh, theme) = (self.wl.qh.clone(), self.theme);
        let w = &mut self.wins[i];
        let part = w.part.take().filter(|_| !w.dirty && w.closing.is_none());
        w.live = part.is_some();
        w.dirty = false;
        let solid = w.spec.solid;
        let size = if solid.is_some() { (1, 1) } else { ((w.w as f32 * w.scale).round().max(1.) as u32, (w.h as f32 * w.scale).round().max(1.) as u32) };
        let len = size.0 as usize * size.1 as usize * 4;
        w.bufs.retain(|b| {
            if !b.busy && b.size != size {
                b.buffer.destroy();
            }
            b.busy || b.size == size
        });
        // The newest frame is the last one.
        let old = match (part, w.bufs.last_mut()) {
            (Some(p), Some(b)) if b.size == size => {
                let s = w.scale;
                let (x0, y0) = (((p.x * s).floor().max(0.) as u32).min(size.0), ((p.y * s).floor().max(0.) as u32).min(size.1));
                let (x1, y1) = (((p.right() * s).ceil().max(0.) as u32).clamp(x0, size.0), ((p.bottom() * s).ceil().max(0.) as u32).clamp(y0, size.1));
                Some((b.pool.mmap()[..len].to_vec(), [x0, y0, x1, y1]))
            }
            _ => None,
        };
        let mut buf = match w.bufs.iter().position(|b| !b.busy) {
            Some(k) => {
                let mut b = w.bufs.remove(k);
                b.pool.mmap()[..len].fill(0);
                b
            }
            None => {
                let Ok(mut pool) = RawPool::new(len, &self.wl.shm) else { return };
                self.next += 1;
                let bid = self.next;
                let buffer = pool.create_buffer(0, size.0 as i32, size.1 as i32, size.0 as i32 * 4, wl_shm::Format::Argb8888, Released { win: id, buf: bid }, &qh);
                Buf { pool, buffer, size, id: bid, busy: false }
            }
        };
        let closing = w.closing.map(|t| t.at(now));
        let (view, out, mouse, down, focused, scale, lw, lh) = (w.spec.view, w.spec.output.clone(), w.mouse.filter(|_| closing.is_none()), w.down, w.focused, w.scale, w.w as f32, w.h as f32);
        let data = &mut buf.pool.mmap()[..len];
        let px = tiny_skia::PixmapMut::from_bytes(data, size.0, size.1).unwrap();
        let mut again = closing.is_some();
        let (mut hits, mut blur, mut input) = (vec![], vec![], None);
        if let Some(c) = solid {
            let mut px = px;
            px.fill(tiny_skia::Color::from_rgba(c.2, c.1, c.0, c.3).unwrap());
            again = false;
        } else {
            let mut g = self.gfx.take().expect("drawing inside a view");
            let mut ui = Ui { c: Canvas::new(px, scale), g: &mut g, th: theme, win: id, out, w: lw, h: lh, mouse, down, focused, now, hits: vec![], blur: vec![], input: None, want: None, again: false, clip: None, mark: None, tint: None, zoom: 1., from: 0. };
            ui.c.only = old.as_ref().map(|(_, [x0, y0, x1, y1])| r(*x0 as f32, *y0 as f32, (x1 - x0) as f32, (y1 - y0) as f32));
            view(self, &mut ui);
            again |= ui.again;
            let way = self.store.str("look", "popup", "slide").to_string();
            // Popups grow out of the bar.
            let from = if crate::bar::at_bottom() { 1. } else { 0. };
            let (side, opened) = self.win(id).map_or((0., now), |w| (w.spec.from, w.opened));
            if side != 0. && way != "none" && !ui.th.calm {
                let t = now.saturating_duration_since(opened).as_secs_f32() / 0.3 * speed();
                let away = match closing { Some(c) => (1. - c).powi(2), None => (1. - t.min(1.)).powi(3) };
                let dx = (away * side * lw).round();
                ui.c.slide((dx * ui.c.s).round() as i32);
                // The blur goes along.
                ui.blur.iter_mut().for_each(|b| b.0.x += dx);
                again |= closing.is_none() && t < 1.;
            } else if let Some(a) = closing {
                if way == "grow" {
                    ui.c.scale(0.94 + 0.06 * a, from);
                }
                ui.c.fade(a);
            } else if ui.th.calm || way == "none" {
            } else if let Some(t) = self.win(id).filter(|w| w.spec.fade > 0).map(|w| now.saturating_duration_since(w.opened).as_secs_f32() / if way == "grow" { 0.26 } else { 0.18 } * speed()).filter(|t| *t < 1.) {
                // Every popup comes the same way: it fades in while it settles into place.
                let k = curve().at(t);
                match way.as_str() {
                    "fade" => {}
                    "grow" => ui.c.scale(0.88 + 0.12 * k, from),
                    _ => ui.c.shift(((10. - 20. * from) * (k - 1.) * ui.c.s).round() as i32),
                }
                ui.c.fade(1. - (1. - t).powi(3));
                again = true;
            }
            let want = ui.want;
            (hits, blur, input) = (std::mem::take(&mut ui.hits), std::mem::take(&mut ui.blur), ui.input.take());
            drop(ui);
            self.gfx = Some(g);
            if let (Some(s), Some(w)) = (want, self.win(id)) {
                if matches!(w.role, Role::Layer(_)) && s != (w.w, w.h) {
                    // Drawn again at the right size; anchored sides keep their length.
                    let keep = |v: u32, z: u32| if z == 0 { 0 } else { v };
                    w.spec.size = (keep(s.0, w.spec.size.0), keep(s.1, w.spec.size.1));
                    let (sw, sh) = w.spec.size;
                    if let Role::Layer(l) = &w.role {
                        l.set_size(sw, sh);
                    }
                    (w.w, w.h) = (if sw == 0 { w.w } else { sw }, if sh == 0 { w.h } else { sh });
                    w.dirty = true;
                    buf.buffer.destroy();
                    return;
                }
            }
        }
        // The view may have closed its own window.
        let Some(i) = self.wins.iter().position(|w| w.id == id) else {
            buf.buffer.destroy();
            return;
        };
        if closing.is_some() {
            (hits, input) = (vec![], Some(vec![]));
            // One that slides out doesn't fade, so it stays blurred to the end.
            if closing.unwrap() < 0.6 && self.wins[i].spec.from == 0. {
                blur = vec![];
            }
        }
        if blur != self.wins[i].blur || (!blur.is_empty() && scale != 1.) {
            let region = rounded(&self.wl.compositor, &blur);
            if let (Some(e), Some(region)) = (&self.wins[i].effect, region) {
                e.set_blur_region(Some(region.wl_region()));
            }
            self.wins[i].blur = blur;
        }
        let w = &mut self.wins[i];
        if input != w.input {
            match &input {
                None => w.surface.set_input_region(None::<&wl_region::WlRegion>),
                Some(l) => if let Ok(rg) = Region::new(&self.wl.compositor) {
                    for b in l {
                        // From the rounded edges, or a box between pixels loses its last row.
                        let (x, y) = (b.x.floor(), b.y.floor());
                        rg.add(x as i32, y as i32, (b.right().ceil() - x) as i32, (b.bottom().ceil() - y) as i32);
                    }
                    w.surface.set_input_region(Some(rg.wl_region()));
                },
            }
            w.input = input;
        }
        w.hits = hits;
        if let Some(v) = &w.viewport {
            v.set_destination(w.w.max(1) as i32, w.h.max(1) as i32);
        }
        w.surface.attach(Some(&buf.buffer), 0, 0);
        match old {
            Some((old, [x0, y0, x1, y1])) => {
                let line = size.0 as usize * 4;
                let (from, to) = (x0 as usize * 4, x1 as usize * 4);
                for (y, (new, old)) in buf.pool.mmap()[..len].chunks_exact_mut(line).zip(old.chunks_exact(line)).enumerate() {
                    if (y0 as usize..y1 as usize).contains(&y) {
                        new[..from].copy_from_slice(&old[..from]);
                        new[to..].copy_from_slice(&old[to..]);
                    } else {
                        new.copy_from_slice(old);
                    }
                }
                w.surface.damage_buffer(x0 as i32, y0 as i32, (x1 - x0) as i32, (y1 - y0) as i32);
            }
            None => w.surface.damage_buffer(0, 0, size.0 as i32, size.1 as i32),
        }
        if solid.is_none() {
            w.surface.frame(&qh, FrameCallbackData(w.surface.clone()));
            w.waiting = true;
        }
        w.surface.commit();
        w.dirty |= again;
        buf.busy = true;
        w.bufs.push(buf);
        // Kept while a button is held: a drag draws again and again.
        if !again && !w.live && w.down.is_none() {
            w.bufs.retain(|b| {
                if !b.busy {
                    b.buffer.destroy();
                }
                b.busy
            });
        }
        // What is under a resting pointer may have changed.
        let under = w.under_at(w.mouse);
        if under != w.under {
            w.under = under;
        }
    }

    // ---- pointer
    fn pointer(&mut self, e: &PointerEvent) {
        let Some(i) = self.wins.iter().position(|w| w.surface == e.surface) else { return };
        let (x, y) = (e.position.0 as f32, e.position.1 as f32);
        let w = &mut self.wins[i];
        let id = w.id;
        let mut todo: Vec<(Act, Ev)> = vec![];
        let ev = |what| Ev { what, x, y, win: id };
        match e.kind {
            PointerEventKind::Enter { serial } | PointerEventKind::Press { serial, .. } | PointerEventKind::Release { serial, .. } => self.wl.serial = serial,
            _ => {}
        }
        match e.kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } | PointerEventKind::Leave { .. } => {
                let leave = matches!(e.kind, PointerEventKind::Leave { .. });
                // No enter comes while a button is held. One still "held" here lost its release to the
                // compositor (overview, screenshot, lock) and would swallow every later click.
                if matches!(e.kind, PointerEventKind::Enter { .. }) {
                    w.down = None;
                    if let Some((_, Some(a))) = w.grabbed.take() {
                        todo.push((a, ev(What::Release(1, false))));
                    }
                }
                w.mouse = (!leave).then_some((x, y));
                if let Some((_, act)) = &w.grabbed {
                    if let (Some(a), false) = (act, leave) {
                        todo.push((a.clone(), ev(What::Drag)));
                    }
                } else if let Some(m) = w.mouse {
                    if let Some(h) = w.top(m) {
                        todo.push((h, ev(What::Move)));
                    }
                }
                let under = w.under_at(w.mouse);
                if under != w.under {
                    w.under = under;
                    w.dirty = true;
                }
                let over = w.mouse.and_then(|m| w.hits.iter().rev().find(|h| h.enter.is_some() && h.r.has(m)).map(|h| (h.r, h.enter.clone().unwrap())));
                if over.as_ref().map(|o| o.0) != w.entered.as_ref().map(|o| o.0) {
                    let old = std::mem::replace(&mut w.entered, over.clone());
                    if matches!(e.kind, PointerEventKind::Enter { .. }) {
                        self.wl.cursor = CursorIcon::Wait; // force
                        self.cursor(CursorIcon::Default);
                    }
                    if let Some(o) = old {
                        (o.1)(self, false);
                    }
                    if let Some(o) = over {
                        (o.1)(self, true);
                    }
                } else if matches!(e.kind, PointerEventKind::Enter { .. }) {
                    self.wl.cursor = CursorIcon::Wait;
                    self.cursor(CursorIcon::Default);
                }
            }
            PointerEventKind::Press { button, .. } => {
                self.glide = None;
                let n = match button { 0x110 => 1, 0x112 => 2, 0x111 => 3, _ => return };
                if w.spec.name == "outside" {
                    return self.close_popup();
                }
                if w.spec.name == "desktop" {
                    let out = w.spec.output.clone();
                    return if n == 3 { crate::desktop::open_menu(self, &out, x, y) };
                }
                w.mouse = Some((x, y));
                if w.grabbed.is_none() {
                    w.down = (n == 1).then_some((x, y));
                    w.dirty = true;
                    let hit = w.hits.iter().rev().find(|h| !h.scroll && h.act.is_some() && h.r.has((x, y))).map(|h| (h.r, h.act.clone()));
                    if let Some((_, Some(a))) = &hit {
                        todo.push((a.clone(), ev(What::Press(n))));
                    }
                    w.grabbed = Some(hit.unwrap_or((R::default(), None)));
                }
            }
            PointerEventKind::Release { button, .. } => {
                let n = match button { 0x110 => 1, 0x112 => 2, 0x111 => 3, _ => return };
                w.down = None;
                w.dirty = true;
                if let Some((b, Some(a))) = w.grabbed.take() {
                    todo.push((a, ev(What::Release(n, b.has((x, y))))));
                }
            }
            PointerEventKind::Axis { horizontal, vertical, source, .. } => {
                let px = |a: smithay_client_toolkit::seat::pointer::AxisScroll| if a.value120 != 0 { a.value120 as f32 / 120. * 48. } else { a.absolute as f32 };
                let (dx, dy) = (px(horizontal), px(vertical));
                let finger = matches!(source, Some(wl_pointer::AxisSource::Finger));
                let now = Instant::now();
                let old = self.glide.take().filter(|g| g.win == id && now - g.last < Duration::from_millis(100));
                if dx != 0. || dy != 0. {
                    if let Some(h) = w.scrolled((x, y)) {
                        todo.push((h.act.clone().unwrap(), ev(What::Scroll(dx, dy))));
                    }
                    w.dirty = true;
                    if finger {
                        let v = old.map_or(0., |g| {
                            let v = dy / (now - g.last).as_secs_f32().max(0.004);
                            if g.v == 0. { v } else { g.v * 0.5 + v * 0.5 }
                        });
                        self.glide = Some(Glide { win: id, at: (x, y), v, last: now, on: false });
                    }
                } else if let (true, Some(g), false) = (vertical.stop, old, self.theme.calm) {
                    // Fingers left while moving: the list rolls on.
                    if g.v.abs() > 150. && now - g.last < Duration::from_millis(60) && w.scrolled(g.at).is_some_and(|h| h.glide) {
                        self.glide = Some(Glide { last: now, on: true, v: g.v.clamp(-5000., 5000.), ..g });
                        self.after(10, App::roll);
                    }
                }
            }
        }
        for (a, e) in todo {
            a(self, e);
        }
    }

    /// One step of a list that rolls on by itself
    fn roll(&mut self) {
        let Some(g) = self.glide.as_mut().filter(|g| g.on) else { return };
        let dt = g.last.elapsed().as_secs_f32().min(0.05);
        g.last = Instant::now();
        g.v *= (-dt / 0.325).exp();
        let (id, at, dy, slow) = (g.win, g.at, g.v * dt, g.v.abs() < 20.);
        let act = self.win(id).and_then(|w| w.scrolled(at)).filter(|h| h.glide).and_then(|h| h.act.clone());
        let Some(act) = act.filter(|_| !slow) else { return self.glide = None };
        act(self, Ev { what: What::Scroll(0., dy), x: at.0, y: at.1, win: id });
        self.redraw_win(id);
        self.after(10, App::roll);
    }

    // ---- keyboard
    fn key(&mut self, e: KeyEvent, repeat: bool) {
        let m = self.wl.mods;
        let k = Key { sym: e.keysym, text: e.utf8, shift: m.shift, ctrl: m.ctrl, alt: m.alt, logo: m.logo, repeat };
        let Some(w) = self.wins.iter_mut().find(|w| w.focused && w.closing.is_none()) else { return };
        w.dirty = true;
        if let Some(f) = w.spec.key {
            let id = w.id;
            f(self, id, &k);
        }
    }
}

/// Speed of the fingers on the touchpad, and later of the list they let go
struct Glide {
    win: u32,
    at: (f32, f32),
    /// Pixels a second
    v: f32,
    last: Instant,
    on: bool,
}
impl Win {
    /// The topmost scroll area there, or else whoever takes all events
    fn scrolled(&self, at: (f32, f32)) -> Option<&Hit> {
        let mut h = self.hits.iter().rev().filter(|h| h.act.is_some() && h.r.has(at));
        h.clone().find(|h| h.scroll).or_else(|| h.next())
    }
    fn under_at(&self, m: Option<(f32, f32)>) -> Vec<usize> {
        m.map_or(vec![], |m| self.hits.iter().enumerate().filter(|h| h.1.r.has(m)).map(|h| h.0).collect())
    }
    fn top(&self, m: (f32, f32)) -> Option<Act> {
        self.hits.iter().rev().find(|h| !h.scroll && h.act.is_some() && h.r.has(m)).and_then(|h| h.act.clone())
    }
}

/// A region of boxes with round corners, as strips
fn rounded(c: &CompositorState, boxes: &[(R, f32)]) -> Option<Region> {
    let rg = Region::new(c).ok()?;
    for (b, rad) in boxes {
        let (x, y, w, h) = (b.x.round() as i32, b.y.round() as i32, b.w.round() as i32, b.h.round() as i32);
        let n = (rad.round() as i32).min(h / 2).min(w / 2);
        for i in 0..n {
            let d = n as f32 - i as f32 - 0.5;
            let cut = (n as f32 - ((n * n) as f32 - d * d).max(0.).sqrt()).round() as i32;
            rg.add(x + cut, y + i, w - 2 * cut, 1);
            rg.add(x + cut, y + h - 1 - i, w - 2 * cut, 1);
        }
        rg.add(x, y + n, w, h - 2 * n);
    }
    Some(rg)
}

pub fn theme(s: &Store) -> Theme {
    let t = crate::skins::theme(s, s.bool("look", "light", false));
    set_round(t.round);
    set_speed(s.num("look", "speed", 100.) as f32 / 100.);
    set_curve(Curve::named(s.str("look", "ease", "smooth")));
    set_text_size(s.num("look", "textSize", 100.) as f32 / 100.);
    t
}

/// Connects and runs until `app.exit`. `start` runs once, when the outputs are known.
pub fn main_loop(greeter: bool, start: fn(&mut App)) {
    let conn = Connection::connect_to_env().expect("no Wayland compositor");
    let (globals, mut queue) = registry_queue_init(&conn).unwrap();
    let qh: QueueHandle<App> = queue.handle();
    let mut lp: EventLoop<App> = EventLoop::try_new().unwrap();
    let (tx, rx) = channel::channel::<Job>();
    lp.handle().insert_source(rx, |e, _, app| if let channel::Event::Msg(f) = e { f(app) }).unwrap();
    let store = Store::load();
    let mut app = App {
        wl: Wl {
            registry: RegistryState::new(&globals),
            seats: SeatState::new(&globals, &qh),
            outputs: OutputState::new(&globals, &qh),
            compositor: CompositorState::bind(&globals, &qh).unwrap(),
            shm: Shm::bind(&globals, &qh).unwrap(),
            locks: SessionLockState::new(&globals, &qh),
            lock: None,
            layers: LayerShell::bind(&globals, &qh).expect("no layer shell"),
            xdg: XdgShell::bind(&globals, &qh).ok(),
            effects: BackgroundEffectState::new(&globals, &qh),
            viewporter: globals.bind(&qh, 1..=1, Quiet).ok(),
            fractions: globals.bind(&qh, 1..=1, Quiet).ok(),
            idle: globals.bind(&qh, 1..=1, Quiet).ok(),
            typing: globals.bind(&qh, 1..=1, Quiet).ok(),
            inhibitor: None,
            pointer: None,
            keyboard: None,
            seat: None,
            serial: 0,
            mods: Modifiers::default(),
            cursor: CursorIcon::Default,
            conn: conn.clone(),
            qh,
        },
        lp: lp.handle(),
        tx: Tx(tx),
        theme: theme(&store),
        store,
        wins: vec![],
        outs: vec![],
        exit: false,
        greeter,
        gfx: Some(Box::new(Gfx { text: Text::new(), icons: Default::default(), anims: Default::default() })),
        next: 0,
        popup: None,
        saving: None,
        glide: None,
        s: Default::default(),
    };
    queue.roundtrip(&mut app).unwrap();
    queue.roundtrip(&mut app).unwrap();
    start(&mut app);
    app.outputs_changed();
    WaylandSource::new(conn, queue).insert(lp.handle()).unwrap();
    let sig = lp.get_signal();
    lp.run(None, &mut app, |app| {
        app.draw_all();
        if app.exit {
            let _ = app.wl.conn.flush();
            sig.stop();
        }
    }).unwrap();
    if app.saving.is_some() {
        app.store.save();
    }
}

// ---- protocol plumbing
struct Quiet;
impl<I: Proxy> Dispatch2<I, App> for Quiet {
    fn event(&self, _: &mut App, _: &I, _: I::Event, _: &Connection, _: &QueueHandle<App>) {}
}
struct Scale(u32);
impl Dispatch2<WpFractionalScaleV1, App> for Scale {
    fn event(&self, app: &mut App, _: &WpFractionalScaleV1, e: wp_fractional_scale_v1::Event, _: &Connection, _: &QueueHandle<App>) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = e {
            if let Some(w) = app.win(self.0) {
                w.scale = scale as f32 / 120.;
                w.dirty = true;
            }
        }
    }
}
struct Released {
    win: u32,
    buf: u32,
}
impl Dispatch2<wl_buffer::WlBuffer, App> for Released {
    fn event(&self, app: &mut App, _: &wl_buffer::WlBuffer, e: wl_buffer::Event, _: &Connection, _: &QueueHandle<App>) {
        if let (wl_buffer::Event::Release, Some(w)) = (e, app.win(self.win)) {
            let keep = w.dirty || w.live || w.down.is_some();
            if let Some(i) = w.bufs.iter().position(|b| b.id == self.buf) {
                w.bufs[i].busy = false;
                if !keep {
                    w.bufs.remove(i).buffer.destroy();
                }
            }
        }
    }
}
impl CompositorHandler for App {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: i32) {}
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, s: &wl_surface::WlSurface, _: u32) {
        if let Some(w) = self.wins.iter_mut().find(|w| w.surface == *s) {
            w.waiting = false;
        }
    }
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
}
impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.wl.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.outputs_changed();
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.outputs_changed();
    }
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        // The state still lists it at this point.
        self.after(1, |a| a.outputs_changed());
    }
}
impl App {
    fn configured(&mut self, s: &wl_surface::WlSurface, size: (u32, u32)) {
        if let Some(w) = self.wins.iter_mut().find(|w| w.surface == *s) {
            let size = (if size.0 == 0 { w.w.max(1) } else { size.0 }, if size.1 == 0 { w.h.max(1) } else { size.1 });
            w.dirty |= size != (w.w, w.h) || !w.ready;
            w.waiting &= w.ready;
            (w.w, w.h) = size;
            w.ready = true;
        }
    }
}
impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, l: &LayerSurface) {
        // Its output is gone.
        if let Some(id) = self.wins.iter().find(|w| w.surface == *l.wl_surface()).map(|w| w.id) {
            self.destroy(id);
        }
    }
    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, l: &LayerSurface, c: LayerSurfaceConfigure, _: u32) {
        self.configured(l.wl_surface(), c.new_size);
    }
}
impl WindowHandler for App {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, win: &Window) {
        if let Some((id, name)) = self.wins.iter().find(|w| w.surface == *win.wl_surface()).map(|w| (w.id, w.spec.name)) {
            crate::window_closing(self, name);
            self.close(id);
        }
    }
    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, w: &Window, c: WindowConfigure, _: u32) {
        let n = |v: Option<std::num::NonZeroU32>| v.map_or(0, |v| v.get());
        self.configured(w.wl_surface(), (n(c.new_size.0), n(c.new_size.1)));
    }
}
impl SessionLockHandler for App {
    fn locked(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        crate::lock::locked(self);
    }
    fn finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        crate::lock::refused(self);
    }
    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, s: SessionLockSurface, c: SessionLockSurfaceConfigure, _: u32) {
        self.configured(s.wl_surface(), c.new_size);
    }
}
impl BackgroundEffectHandler for App {
    fn background_effect_state(&mut self) -> &mut BackgroundEffectState {
        &mut self.wl.effects
    }
    fn update_capabilities(&mut self) {}
}
impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.wl.shm
    }
}
impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.wl.seats
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat, c: Capability) {
        self.wl.seat = Some(seat.clone());
        if c == Capability::Keyboard && self.wl.keyboard.is_none() {
            let lp = self.lp.clone();
            self.wl.keyboard = self.wl.seats.get_keyboard_with_repeat(qh, &seat, None, lp, Box::new(|app: &mut App, _, e| app.key(e, true))).ok();
        }
        if c == Capability::Pointer && self.wl.pointer.is_none() {
            let s = self.wl.compositor.create_surface(qh);
            self.wl.pointer = self.wl.seats.get_pointer_with_theme::<App, SurfaceData<()>>(qh, &seat, self.wl.shm.wl_shm(), s, ThemeSpec::System).ok();
        }
    }
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, c: Capability) {
        if c == Capability::Keyboard {
            if let Some(k) = self.wl.keyboard.take() {
                k.release();
            }
        }
        if c == Capability::Pointer {
            self.wl.pointer = None;
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}
impl KeyboardHandler for App {
    fn enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, s: &wl_surface::WlSurface, _: u32, _: &[u32], _: &[Keysym]) {
        for w in &mut self.wins {
            w.focused = w.surface == *s;
            w.dirty |= w.focused;
        }
    }
    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, s: &wl_surface::WlSurface, _: u32) {
        if let Some(w) = self.wins.iter_mut().find(|w| w.surface == *s) {
            (w.focused, w.dirty) = (false, true);
        }
    }
    fn press_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, e: KeyEvent) {
        self.key(e, false);
    }
    fn repeat_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, e: KeyEvent) {
        self.key(e, true);
    }
    fn release_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, _: KeyEvent) {}
    fn update_keymap(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, m: Keymap<'_>) {
        crate::keys::keymap(self, m.as_string());
    }
    fn update_modifiers(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, m: Modifiers, _: RawModifiers, _: u32) {
        self.wl.mods = m;
        if let Some((id, f)) = self.wins.iter().find(|w| w.focused).and_then(|w| Some((w.id, w.spec.mods?))) {
            f(self, id, m);
        }
    }
}
impl PointerHandler for App {
    fn pointer_frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_pointer::WlPointer, events: &[PointerEvent]) {
        for e in events {
            self.pointer(e);
        }
    }
}
delegate_registry!(App);
impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.wl.registry
    }
    registry_handlers![OutputState, SeatState];
}
smithay_client_toolkit::delegate_dispatch2!(App);
