//! Animations: how the shell and the windows of niri move, with a preset for each style
use super::{Page, number, system};
use crate::{app::App, gfx::*, styles::{MOTION, STYLES, Style, motion}, ui::*};
use serde_json::Value;

/// How windows open
struct Opening {
    id: &'static str,
    name: &'static str,
    /// Size and place they start from, in window sizes
    from: (f32, f32),
    /// Duration and curve, or a spring, in the words of niri
    how: &'static str,
    /// Milliseconds and size at the end of closing
    close: (u32, f32),
}
const fn opening(id: &'static str, name: &'static str, from: (f32, f32), how: &'static str, close: (u32, f32)) -> Opening {
    Opening { id, name, from, how, close }
}
static OPENINGS: [Opening; 7] = [
    opening("zoom", "Zoom", (0.88, 0.), "duration-ms 280; curve \"cubic-bezier\" 0.16 1.0 0.3 1.0", (180, 0.94)),
    opening("pop", "Pop", (0.78, 0.), "spring damping-ratio=0.6 stiffness=500 epsilon=0.001", (180, 0.84)),
    opening("rise", "Rise", (0.94, 0.07), "duration-ms 260; curve \"cubic-bezier\" 0.1 0.9 0.2 1.0", (150, 0.95)),
    opening("slide", "Slide up", (1., 0.3), "duration-ms 260; curve \"cubic-bezier\" 0.1 0.9 0.2 1.0", (180, 1.)),
    opening("glide", "Glide", (0.87, 0.), "duration-ms 410; curve \"cubic-bezier\" 0.23 1.0 0.32 1.0", (150, 0.87)),
    opening("genie", "Genie", (0.2, 0.55), "duration-ms 520; curve \"cubic-bezier\" 0.3 0.0 0.2 1.0", (430, 0.2)),
    opening("fade", "Fade", (1., 0.), "duration-ms 180; curve \"ease-out-quad\"", (150, 1.)),
];
/// The window pours into a narrow neck below it, where the Dock is, as on a Mac. `q`: how far it is gone
// shortcut: always towards the middle below; niri does not tell where the icon of the app is
fn genie(name: &str, q: &str) -> String {
    format!("custom-shader r\"
            vec4 {name}(vec3 at, vec3 size) {{
                float q = {q};
                float end = 1.22;
                float bend = smoothstep(0.0, 0.5, q);
                float y = at.y;
                float neck = smoothstep(0.0, 1.0, clamp(y / end, 0.0, 1.0));
                float wide = mix(1.0, 0.07, bend * mix(neck, 1.0, smoothstep(0.55, 1.0, q)));
                float down = smoothstep(0.22, 1.0, q) * end;
                float tall = mix(1.0, end, bend * (1.0 - q));
                vec2 c = vec2((at.x - 0.5) / wide + 0.5, (y - down) / tall);
                if (c.x < 0.0 || c.x > 1.0 || c.y < 0.0 || c.y > 1.0 || y > end) return vec4(0.0);
                vec3 t = niri_geo_to_tex * vec3(c, 1.0);
                return texture2D(niri_tex, t.st) * (1.0 - smoothstep(0.9, 1.0, q));
            }}\"")
}
/// The animations part of windows.kdl
pub fn kdl(w: &Value) -> String {
    let slow = w["slowdown"].as_f64();
    if slow == Some(0.) {
        return "animations { off; }\n".into();
    }
    let mut t = slow.map_or(String::new(), |n| format!("    slowdown {n}\n"));
    let id = w["opening"].as_str().unwrap_or("");
    if id == "none" {
        t += "    window-open { off; }\n    window-close { off; }\n";
    } else if let Some(o) = OPENINGS.iter().find(|o| o.id == id) {
        // `p` is how far it is on its way, `k` how much of it is seen
        let shader = |name: &str, size: f32, dy: f32, p: &str, k: &str| format!("custom-shader r\"
            vec4 {name}(vec3 at, vec3 size) {{
                float p = {p};
                float s = {size:.3} + {:.3} * p;
                vec3 c = vec3((at.xy - vec2(0.5)) / s + vec2(0.5, 0.5 - {dy:.3} * (1.0 - p)), 1.0);
                vec3 t = niri_geo_to_tex * c;
                return texture2D(niri_tex, t.st) * {k};
            }}\"", 1. - size);
        let (open, close) = if id == "genie" {
            (genie("open_color", "1.0 - niri_clamped_progress"), genie("close_color", "niri_clamped_progress"))
        } else {
            (shader("open_color", o.from.0, o.from.1, "niri_progress", "smoothstep(0.0, 0.6, niri_clamped_progress)"), shader("close_color", o.close.1, o.from.1, "1.0 - niri_clamped_progress", "(1.0 - niri_clamped_progress)"))
        };
        t += &format!("    window-open {{\n        {}\n        {}\n    }}\n", o.how, open);
        t += &format!("    window-close {{\n        duration-ms {}; curve \"ease-out-quad\"\n        {}\n    }}\n", o.close.0, close);
    }
    if let Some((d, s)) = match w["spring"].as_str() { Some("smooth") => Some((1., 800)), Some("bouncy") => Some((0.7, 500)), Some("quick") => Some((1., 1800)), _ => None } {
        for part in ["workspace-switch", "horizontal-view-movement", "window-movement", "window-resize"] {
            t += &format!("    {part} {{ spring damping-ratio={d:.1} stiffness={s} epsilon=0.0001; }}\n");
        }
    }
    if t.is_empty() { t } else { format!("animations {{\n    on\n{t}}}\n") }
}
fn split(k: &'static str) -> (&'static str, &'static str) {
    k.split_once('.').unwrap()
}
fn play(a: &mut App) {
    a.s.settings.data.demo = Some(Tween::new(0., 1., 450, Ease::Linear));
    a.redraw("settings");
}
fn write(a: &mut App) {
    system::write_windows(a);
    play(a);
}

pub fn page(p: &mut Page) {
    let calm = p.a.theme.calm;
    p.group("");
    p.switch("Reduce motion", "look.reduceMotion", false).words("animation accessibility").note("No sliding, growing or fading in macshell");
    p.custom("Preview", |_, _| 118., preview);
    p.foot("Click the picture to see it again. Windows open the same way everywhere.");
    p.group("Preset");
    let same = |s: &Style| MOTION.into_iter().zip(motion(s.id)).all(|(k, v)| p.a.store.get(split(k).0, split(k).1) == &v);
    // Some move alike; the style that is on goes first.
    let on = crate::styles::of(&p.a.store);
    let now = STYLES.iter().position(|s| s.id == on.id && same(s)).or_else(|| STYLES.iter().position(same));
    p.tiles("Preset", STYLES.iter().map(|s| s.name.to_string()).collect(), now, (104., 50.), |_, ui, b, i| graph(ui, b, STYLES[i].id), |a, i| {
        for (k, v) in MOTION.into_iter().zip(motion(STYLES[i].id)) {
            a.store.put(split(k).0, split(k).1, v);
        }
        super::apply_all(a);
        play(a);
    }).off(calm).words("style os macos android material windows gnome kde omarchy hyprland");
    p.foot("How each system moves. A new style in Appearance brings its own along.");

    p.group("Bar, Dock, menus and popups");
    p.slide("Speed", "look.speed", 100., (25., 300., 5.), "%").off(calm).words("animation fast slow duration").then(play);
    p.choice("Popups", "look.popup", "slide", &[("slide", "Slide"), ("grow", "Grow"), ("fade", "Fade"), ("none", "At once")]).off(calm).words("animation menu open").then(play);
    p.choice("Movement", "look.ease", "smooth", &[("smooth", "Smooth"), ("spring", "Springy"), ("snappy", "Snappy")]).off(calm).words("curve easing bounce spring").then(play);
    p.switch("Bouncy workspaces in the bar", "spaces.bounce", true).off(calm).words("spring");

    p.group("Windows");
    let speed = system::setting(p, "windows", "slowdown", &["animations", "slowdown"], 1.);
    let off = speed == 0.;
    let l = [0., 0.5, 1., 2.];
    p.choice_by("Speed of windows", ["Off", "Fast", "Normal", "Slow"].map(String::from).to_vec(), l.iter().position(|x| *x == speed), move |a, i| system::set_window(a, "slowdown", number(l[i]))).reset("windows.slowdown").words("animation motion");
    let mut ways = vec![("own", "From niri")];
    ways.extend(OPENINGS.iter().map(|o| (o.id, o.name)));
    ways.push(("none", "At once"));
    p.choice("Open and close", "windows.opening", "own", &ways).off(off).words("animation effect zoom pop genie minimize").then(write);
    p.choice("Moving and switching", "windows.spring", "own", &[("own", "From niri"), ("smooth", "Smooth"), ("bouncy", "Bouncy"), ("quick", "Quick")]).off(off).words("workspace spring resize").then(write);
    p.foot("From niri: what your own niri configuration says.");
}
/// A popup and a window, coming as they are set to
fn preview(a: &mut App, ui: &mut Ui, b: R) {
    let th = ui.th;
    let t = a.s.settings.data.demo.unwrap_or(Tween::still(1.));
    let t = if th.calm { 1. } else { ui.tween(&t) };
    let area = b.inset(8.);
    ui.click(area, play);
    ui.c.gradient(area, 8., th.primary.mix(th.base, 0.5), th.primary.mix(th.base, 0.8));
    let part = |ui: &mut Ui, at: R, size: f32, dy: f32, seen: f32| {
        let (w, h) = (at.w * size, at.h * size);
        let c = r(at.cx() - w / 2., at.cy() - h / 2. + dy, w, h);
        ui.c.rect(c, 7., th.raised.a(seen));
        for (i, l) in [0.6, 0.4].into_iter().enumerate() {
            ui.c.rect(r(c.x + 10. * size, c.y + (12. + i as f32 * 9.) * size, c.w * l, 4. * size), 2., th.ink.a(0.6 * seen));
        }
        ui.c.rect(r(c.right() - 32. * size, c.bottom() - 17. * size, 22. * size, 9. * size), 4., th.primary.a(seen));
    };
    let (w, h) = (area.w, area.h);
    let seen = (t * 2.).min(1.);
    let popup = r(area.x + w * 0.66, area.y + 12., w * 0.24, h - 30.);
    let k = curve().at(t);
    match a.store.str("look", "popup", "slide") {
        "none" => part(ui, popup, 1., 0., 1.),
        "fade" => part(ui, popup, 1., 0., seen),
        "grow" => part(ui, popup, 0.7 + 0.3 * k, 0., seen),
        _ => part(ui, popup, 1., -14. * (1. - k), seen),
    }
    let id = a.store.str("windows", "opening", "own");
    let o = OPENINGS.iter().find(|o| o.id == id).unwrap_or(&OPENINGS[0]);
    let (k, seen) = if id == "none" || a.store.num("windows", "slowdown", 1.) == 0. { (1., 1.) } else { (if o.id == "pop" { Curve::Spring } else { Curve::Snappy }.at(t), seen) };
    part(ui, r(area.x + w * 0.1, area.y + 14., w * 0.44, h - 28.), o.from.0 + (1. - o.from.0) * k, h * o.from.1 * (1. - k), seen);
}
/// The movement of a style as a curve over time
fn graph(ui: &mut Ui, b: R, id: &str) {
    let th = ui.th;
    let m = motion(id);
    let (c, speed) = (Curve::named(m[2].as_str().unwrap_or("")), m[0].as_f64().unwrap_or(100.) as f32 / 100.);
    ui.c.rect(b, 8., th.ink.a(0.07));
    let (x, y, w, h) = (b.x + 10., b.bottom() - 9., b.w - 20., b.h - 22.);
    ui.c.rect(r(x, y - h, w, 1.), 0., th.ink.a(0.15));
    let n = (w * 2.) as usize;
    for i in 0..=n {
        let t = i as f32 / n as f32;
        ui.c.rect(r(x + t * w - 1., y - h * c.at((t * 1.3 * speed).min(1.)) - 1., 2.4, 2.4), 1.2, th.primary);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn animations_for_niri() {
        assert_eq!(kdl(&json!({})), "");
        assert_eq!(kdl(&json!({ "slowdown": 0, "opening": "pop" })), "animations { off; }\n");
        let t = kdl(&json!({ "opening": "pop", "spring": "bouncy" }));
        assert!(t.contains("0.780 + 0.220 * p") && t.contains("workspace-switch { spring damping-ratio=0.7 stiffness=500"));
        let t = kdl(&json!({ "opening": "genie" }));
        assert!(t.contains("vec4 open_color") && t.contains("vec4 close_color") && t.matches("r\"").count() == 2);
        // Every preset names something there is.
        for s in &STYLES {
            let id = motion(s.id)[3].clone();
            assert!(id.is_null() || OPENINGS.iter().any(|o| id == o.id), "{}", s.id);
        }
    }
}
