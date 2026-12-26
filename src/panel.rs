//! Panels that slide in at the side of the screen, in place of a popup on the bar.
//! `SECTION.place`, `.shape`, `.wide`, `.dim` and `.glass` in the settings say how.
use crate::{app::{App, Spec, View}, gfx::*, ui::*};
use smithay_client_toolkit::shell::wlr_layer::Anchor;

const SHADE: f32 = 30.; // room for the shadow
const GAP: f32 = 8.;

/// Some(true) at the right, Some(false) at the left, None on the bar
pub fn place(a: &App, section: &str) -> Option<bool> {
    match a.store.str(section, "place", "bar") { "right" => Some(true), "left" => Some(false), _ => None }
}
fn flush(a: &App, section: &str) -> bool {
    a.store.str(section, "shape", "float") == "edge"
}
pub fn width(a: &App, section: &str) -> f32 {
    a.store.num(section, "wide", 360.).clamp(320., 520.) as f32
}
/// How dark the rest of the screen gets, 0..1
pub fn dim(a: &App, section: &str) -> f32 {
    a.store.num(section, "dim", 0.) as f32 / 100.
}
pub fn spec(a: &App, section: &str, right: bool, name: &'static str, out: &str, view: View) -> Spec {
    Spec {
        anchor: Anchor::TOP | Anchor::BOTTOM | if right { Anchor::RIGHT } else { Anchor::LEFT },
        size: ((width(a, section) + SHADE + GAP) as u32, 0), zone: 0, fade: 200, from: if right { 1. } else { -1. },
        ..Spec::layer(name, out, view)
    }
}
/// Draws the panel into its window; returns where it is and how round.
pub fn frame(a: &App, ui: &mut Ui, section: &str, right: bool) -> (R, f32) {
    let w = width(a, section);
    if let Some(g) = a.store.get(section, "glass").as_f64() {
        ui.th.glass.3 = g as f32 / 100.;
    }
    if flush(a, section) {
        let b = r(if right { ui.w - w } else { 0. }, 0., w, ui.h);
        // Round only towards the screen: the other corners are outside.
        ui.panel(r(if right { b.x } else { -40. }, 0., w + 40., b.h), 24.);
        ui.input_only(vec![b]);
        return (b, 0.);
    }
    let b = r(if right { ui.w - w - GAP } else { GAP }, GAP, w, ui.h - 2. * GAP);
    ui.panel(b, 24.);
    ui.input_only(vec![b]);
    (b, 24.)
}
