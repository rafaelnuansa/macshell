//! The picture behind everything. Decoded at screen size, drawn once, and not kept.
use crate::{app::{App, Spec}, gfx::*};
use smithay_client_toolkit::shell::wlr_layer::{Anchor, Layer};
use std::{cell::RefCell, collections::HashMap, path::PathBuf};

thread_local!(static READY: RefCell<HashMap<u32, Pixmap>> = Default::default());
use tiny_skia::Pixmap;

pub fn outputs_changed(a: &mut App) {
    let open: Vec<String> = a.wins.iter().filter(|w| w.spec.name == "wallpaper").map(|w| w.spec.output.clone()).collect();
    for o in a.outs.clone() {
        if !open.contains(&o.name) {
            a.open(Spec { layer: Layer::Background, anchor: Anchor::all(), size: (0, 0), ..Spec::layer("wallpaper", &o.name, view) });
        }
    }
}
/// The file for this theme
pub fn path(a: &App) -> String {
    a.store.str("look", "wallpaper", "").into()
}
/// `ui.w`/`ui.h` decide the size, so a new resolution just draws again.
fn view(a: &mut App, ui: &mut crate::ui::Ui) {
    ui.input_only(vec![]);
    ui.c.rect(ui.all(), 0., Col::hex(0x1c1c1e));
    let (id, w, h) = (ui.win, (ui.w * ui.c.s).round() as u32, (ui.h * ui.c.s).round() as u32);
    if let Some(p) = READY.with(|r| r.borrow_mut().remove(&id)) {
        if (p.width(), p.height()) == (w, h) {
            return ui.c.image(&p, ui.all(), 0., 1.);
        }
    }
    let p = PathBuf::from(path(a));
    a.bg(move || load(&p, w, h, true), move |a, p| {
        if let Some(p) = p {
            READY.with(|r| r.borrow_mut().insert(id, p));
            a.redraw_win(id);
        }
    });
}
