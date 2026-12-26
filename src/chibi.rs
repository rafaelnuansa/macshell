//! Small anime characters, drawn here: they blink, sleep at night, listen along to music and
//! talk when clicked. Also the item "sys:anime" of the bar.
use crate::{app::App, bar, desktop, extras, gfx::*, media, ui::*};
use smithay_client_toolkit::reexports::calloop::RegistrationToken;
use std::collections::HashMap;

/// Id, name, hair, eyes, clothes, and what is on the head: hair tails, animal ears
pub const WHO: [(&str, &str, u32, u32, u32, &str); 6] = [
    ("yuki", "Yuki", 0xb9cdf2, 0x4a7fe0, 0x5b6ee1, "tails"),
    ("hana", "Hana", 0xf7a8c4, 0xd6457f, 0xffffff, "long"),
    ("kuro", "Kuro", 0x34344a, 0xe0a526, 0x8b5cf6, "cat"),
    ("momo", "Momo", 0xf29a4a, 0x3f9b63, 0xc8413b, "fox"),
    ("sora", "Sora", 0x3f7fc4, 0x1fa6a0, 0x2f3b52, "short"),
    ("mint", "Mint", 0x7fdcc4, 0x7a52c7, 0x39404f, "bun"),
];
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Mood {
    Open,
    Blink,
    Happy,
    Asleep,
}
#[derive(Default)]
pub struct State {
    timer: Option<RegistrationToken>,
    blink: bool,
    round: usize,
    /// Which widget speaks (0: the one in the bar), what, and until when it is happy
    says: Option<(u64, &'static str)>,
    quiet: Option<RegistrationToken>,
    drawn: HashMap<(usize, Mood, bool, u32), Img>,
}
fn svg_of(i: usize, mood: Mood, music: bool) -> String {
    let (_, _, hair, eyes, cloth, head) = WHO[i];
    let h = |c: Col| format!("#{:06x}", c.to_hex());
    let (hair, eye) = (Col::hex(hair), Col::hex(eyes));
    let (dark, light, line) = (h(hair.mix(Col::BLACK, 0.2)), h(hair.mix(Col::WHITE, 0.4)), h(hair.mix(Col::BLACK, 0.62)));
    let (hair, cloth_dark, cloth) = (h(hair), h(Col::hex(cloth).mix(Col::BLACK, 0.22)), h(Col::hex(cloth)));
    let back = match head {
        "tails" => format!("<path d='M44 66C8 60-4 112 12 176C16 190 24 196 28 188C36 164 36 128 54 100Z M156 66C192 60 204 112 188 176C184 190 176 196 172 188C164 164 164 128 146 100Z'/><circle cx='40' cy='72' r='9' fill='{cloth}'/><circle cx='160' cy='72' r='9' fill='{cloth}'/>"),
        "long" | "fox" => "<path d='M34 96C26 140 22 176 34 206C60 214 140 214 166 206C178 176 174 140 166 96Z'/>".into(),
        "bun" => "<circle cx='52' cy='36' r='22'/><circle cx='148' cy='36' r='22'/><path d='M38 96C34 124 36 146 46 158L154 158C164 146 166 124 162 96Z'/>".into(),
        _ => "<path d='M38 96C32 126 36 150 50 160L150 160C164 150 168 126 162 96Z'/>".into(),
    };
    let ears = match head {
        "cat" | "fox" => {
            let y = if head == "fox" { 0 } else { 10 };
            format!("<path d='M42 74L38 {y}L86 36Z M158 74L162 {y}L114 36Z' fill='{hair}' stroke='{line}' stroke-width='3' stroke-linejoin='round'/><path d='M50 58L47 {}L72 40Z M150 58L153 {}L128 40Z' fill='#ffc3cf'/>", y + 19, y + 19)
        }
        _ => String::new(),
    };
    let eye = |x: i32| match mood {
        Mood::Open => format!("<ellipse cx='{x}' cy='124' rx='13' ry='17' fill='#fff'/><ellipse cx='{x}' cy='125' rx='11.5' ry='15.5' fill='{}'/><ellipse cx='{x}' cy='131' rx='9' ry='9' fill='{}'/><ellipse cx='{x}' cy='123' rx='5' ry='7.5' fill='#1d1826'/><circle cx='{}' cy='117' r='4.6' fill='#fff'/><circle cx='{}' cy='132' r='2.4' fill='#fff'/><path d='M{} 117Q{x} 98 {} 117' fill='none' stroke='#2a2030' stroke-width='4.5' stroke-linecap='round'/>", h(eye.mix(Col::BLACK, 0.3)), h(eye.mix(Col::WHITE, 0.25)), x - 4, x + 4, x - 14, x + 14),
        Mood::Happy => format!("<path d='M{} 130Q{x} 108 {} 130' fill='none' stroke='#2a2030' stroke-width='4.5' stroke-linecap='round'/>", x - 12, x + 12),
        _ => format!("<path d='M{} 122Q{x} 136 {} 122' fill='none' stroke='#2a2030' stroke-width='4.5' stroke-linecap='round'/>", x - 12, x + 12),
    };
    let mouth = match mood {
        Mood::Happy => "<path d='M90 146Q100 166 110 146Z' fill='#d8455c' stroke='#7c2436' stroke-width='2.5' stroke-linejoin='round'/>",
        Mood::Asleep => "<ellipse cx='100' cy='151' rx='4' ry='3' fill='#b3485a'/>",
        _ => "<path d='M92 148Q96 153 100 148Q104 153 108 148' fill='none' stroke='#8a3a48' stroke-width='3' stroke-linecap='round'/>",
    };
    let phones = if music { "<path d='M36 104C30 6 170 6 164 104' fill='none' stroke='#2b2b34' stroke-width='9'/><rect x='24' y='92' width='22' height='42' rx='10' fill='#ff5c8a' stroke='#2b2b34' stroke-width='3'/><rect x='154' y='92' width='22' height='42' rx='10' fill='#ff5c8a' stroke='#2b2b34' stroke-width='3'/>" } else { "" };
    let sleep = if mood == Mood::Asleep { "<path d='M160 40h16l-16 18h16M182 14h12l-12 14h12' fill='none' stroke='#8fa8ff' stroke-width='4.5' stroke-linecap='round' stroke-linejoin='round'/>" } else { "" };
    format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 200 224'>\
<g fill='{dark}' stroke='{line}' stroke-width='3'>{back}</g>{ears}\
<path d='M54 224C54 186 74 172 100 172C126 172 146 186 146 224Z' fill='{cloth}' stroke='{line}' stroke-width='3'/><path d='M80 176L100 200L120 176L112 170H88Z' fill='{cloth_dark}'/><path d='M88 164V174Q100 186 112 174V164Z' fill='#f6cdb8'/>\
<path d='M46 98C44 146 72 170 100 172C128 170 156 146 154 98C150 50 50 50 46 98Z' fill='#ffe6d8' stroke='{line}' stroke-width='3'/>\
<ellipse cx='62' cy='144' rx='10' ry='5.5' fill='#ff8fa3' opacity='.55'/><ellipse cx='138' cy='144' rx='10' ry='5.5' fill='#ff8fa3' opacity='.55'/>{}{}{mouth}\
<path d='M38 124C24 36 68 20 100 20C132 20 176 36 162 124C158 112 154 98 149 88C146 98 138 104 128 107C131 97 129 86 125 78C116 93 98 104 78 107C86 97 89 88 89 80C78 94 62 100 52 102C46 108 42 114 38 124Z' fill='{hair}' stroke='{line}' stroke-width='3' stroke-linejoin='round'/>\
<path d='M62 50Q82 34 108 36' fill='none' stroke='{light}' stroke-width='7' stroke-linecap='round' opacity='.8'/>{phones}{sleep}</svg>", eye(74), eye(126))
}
fn index(id: &str) -> usize {
    WHO.iter().position(|w| w.0 == id).unwrap_or(0)
}
/// `key`: the widget it stands in, 0 for the bar
fn mood(a: &App, key: u64) -> Mood {
    let c = &a.s.chibi;
    let hour: u32 = bar::time("%H", None).parse().unwrap_or(12);
    match () {
        _ if c.says.is_some_and(|s| s.0 == key) => Mood::Happy,
        _ if media::active(a).is_some_and(|p| p.playing) => if c.blink { Mood::Happy } else { Mood::Open },
        _ if a.store.bool("anime", "sleep", true) && !(6..23).contains(&hour) => Mood::Asleep,
        _ if c.blink => Mood::Blink,
        _ => Mood::Open,
    }
}
/// Fits it into `b`, standing on its lower edge
pub fn draw(a: &mut App, ui: &mut Ui, b: R, id: &str, key: u64) {
    let (i, m) = (index(id), mood(a, key));
    let music = media::active(a).is_some_and(|p| p.playing);
    let w = b.w.min(b.h * 200. / 224.);
    let px = (w * ui.c.s).round() as u32;
    let l = &mut a.s.chibi.drawn;
    // A few sizes and moods are all there is; other screens or sizes start again.
    if l.len() > 40 {
        l.clear();
    }
    let img = l.entry((i, m, music, px)).or_insert_with(|| {
        let s = svg_of(i, m, music);
        Img::new(svg(s.as_bytes(), px, (px as f32 * 1.12).round() as u32).unwrap_or_else(|| tiny_skia::Pixmap::new(1, 1).unwrap()))
    }).clone();
    ui.c.image(&img, r(b.cx() - w / 2., b.bottom() - w * 1.12, w, w * 1.12), 0., 1.);
}
pub fn says(a: &App, key: u64) -> Option<&'static str> {
    a.s.chibi.says.filter(|s| s.0 == key).map(|s| s.1)
}
fn redraw(a: &mut App) {
    if extras::is_on(a, "anime") {
        a.redraw("bar");
    }
    desktop::redraw(a, &["anime"]);
}
/// A click: it is happy and says something
pub fn pat(a: &mut App, key: u64) {
    let hour: u32 = bar::time("%H", None).parse().unwrap_or(12);
    let c = &mut a.s.chibi;
    c.round += 1;
    let s = [
        match hour { 5..=10 => "Good morning!", 11..=17 => "Good afternoon!", 18..=22 => "Good evening!", _ => "Still awake? Rest soon!" },
        "You're doing great!", "Ganbatte!", "Drink some water~", "Hehe, that tickles!", "Time for a short break?", "One thing at a time.", "Nya~",
    ];
    c.says = Some((key, s[(c.round - 1) % s.len()]));
    let mut t = c.quiet.take();
    a.cancel(&mut t);
    a.s.chibi.quiet = Some(a.after(3000, |a| {
        (a.s.chibi.quiet, a.s.chibi.says) = (None, None);
        redraw(a);
    }));
    redraw(a);
}
/// Blinks while one can be seen
pub fn update(a: &mut App) {
    let mut t = a.s.chibi.timer.take();
    a.cancel(&mut t);
    let shown = extras::is_on(a, "anime") || desktop::seen(a, "anime");
    if !shown || a.theme.calm || a.wl.lock.is_some() {
        if a.s.chibi.blink {
            a.s.chibi.blink = false;
            redraw(a);
        }
        return;
    }
    let c = &mut a.s.chibi;
    c.round += 1;
    // Not quite regular
    let wait = if c.blink { 140 } else { 2600 + (c.round * 1237 % 2900) as u64 };
    a.s.chibi.timer = Some(a.after(wait, |a| {
        (a.s.chibi.timer, a.s.chibi.blink) = (None, !a.s.chibi.blink);
        redraw(a);
        update(a);
    }));
}
pub fn bar_item(a: &mut App, ui: &mut Ui, right: f32) -> f32 {
    let z = bar::height() - 3.;
    let words = says(a, 0).filter(|_| bar::side().is_none());
    let f = font(12.).medium();
    let tw = words.map_or(0., |t| ui.width(t, f) + 8.);
    let w = z * 0.9 + tw + 10.;
    let x = right - w;
    bar::button(ui, x, w, false, |a, n| if n == 3 { crate::ipc::shell(a, &["settings", "open", "desktop"]); } else { pat(a, 0) });
    let who = a.store.str("anime", "who", "yuki").to_string();
    draw(a, ui, r(x + 5., 2., z * 0.9, z), &who, 0);
    if let Some(t) = words {
        ui.text(r(x + 9. + z * 0.9, 0., tw, bar::height()), t, f, Al::Left);
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_can_be_drawn() {
        for i in 0..WHO.len() {
            for m in [Mood::Open, Mood::Blink, Mood::Happy, Mood::Asleep] {
                let p = svg(svg_of(i, m, i % 2 == 0).as_bytes(), 100, 112).unwrap();
                // The face is there, and the corner is clear.
                assert!(p.pixel(50, 68).unwrap().alpha() == 255 && p.pixel(0, 111).unwrap().alpha() == 0, "{} {m:?}", WHO[i].0);
            }
        }
    }
}
