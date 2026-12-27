//! What the music sounds like right now, as bars. `cava` listens; it runs only while something
//! plays and a visualizer shows.
use crate::{app::App, gfx::*, media, playbar, playing, ui::*};
use std::{collections::HashMap, io::{Read, Write}, os::unix::process::CommandExt, process::{Child, Command, Stdio}};

const BARS: usize = 24;
const SETUP: &str = "[general]\nbars = 24\nframerate = RATE\nsleep_timer = 2\n[output]\nmethod = raw\nraw_target = /dev/stdout\ndata_format = binary\nbit_format = 8bit\nchannels = mono\n";
/// Looks of the visualizer
pub const STYLES: [(&str, &str); 6] = [("off", "Off"), ("bars", "Bars"), ("mirror", "Mirrored"), ("line", "Wave"), ("dots", "Dots"), ("fill", "Hills")];

#[derive(Default)]
pub struct State {
    cava: Option<Child>,
    levels: [u8; BARS],
    /// Where it was drawn, per window
    at: HashMap<u32, R>,
}
pub fn installed() -> bool {
    std::env::var("PATH").is_ok_and(|p| p.split(':').any(|d| std::path::Path::new(d).join("cava").exists()))
}
/// Starts and stops it as needed
pub fn update(a: &mut App) {
    let want = media::active(a).is_some_and(|p| p.playing) && (playbar::waves(a) || playing::waves(a)) && a.find("lock").is_none() && !crate::battery::saving(a);
    if want == a.s.wave.cava.is_some() {
        return;
    }
    if let Some(mut c) = a.s.wave.cava.take() {
        let _ = c.kill();
        let _ = c.wait();
        a.s.wave.levels = [0; BARS];
        return;
    }
    let rate = a.store.num("media", "waveRate", 25.) as u32;
    let mut c = Command::new("cava");
    c.args(["-p", "/dev/stdin"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    // Ends together with the shell, however that ends
    unsafe { c.pre_exec(|| { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM); Ok(()) }) };
    let Ok(mut c) = c.spawn() else { return };
    if let Some(mut i) = c.stdin.take() {
        let _ = i.write_all(SETUP.replace("RATE", &rate.to_string()).as_bytes());
    }
    let (mut out, tx) = (c.stdout.take().unwrap(), a.tx.clone());
    std::thread::spawn(move || {
        let (mut old, mut now) = ([0; BARS], [0; BARS]);
        while out.read_exact(&mut now).is_ok() {
            // Silence costs nothing.
            if now != old {
                old = now;
                if !tx.send(move |a| show(a, now)) {
                    return;
                }
            }
        }
    });
    a.s.wave.cava = Some(c);
}
/// With other settings
pub fn restart(a: &mut App) {
    if let Some(mut c) = a.s.wave.cava.take() {
        let _ = c.kill();
        let _ = c.wait();
    }
    update(a);
}
fn show(a: &mut App, l: [u8; BARS]) {
    // The last frames may come after it was stopped.
    if a.s.wave.cava.is_none() {
        return;
    }
    a.s.wave.levels = l;
    if playbar::waves(a) {
        // The rest of the bar stays as it is. One at the side is put together of strips.
        let bars: Vec<u32> = a.wins.iter().filter(|w| w.spec.name == "bar").map(|w| w.id).collect();
        for id in bars {
            match a.s.wave.at.get(&id).copied() {
                Some(b) if crate::bar::side().is_none() => a.redraw_part(id, b.inset(-2.)),
                _ => a.redraw_win(id),
            }
        }
    }
    if playing::waves(a) {
        a.redraw(playing::NAME);
    }
}
/// `n` heights of 0..1 out of what was heard
fn heights(l: &[u8; BARS], n: usize) -> Vec<f32> {
    (0..n).map(|i| {
        let (from, to) = (i * BARS / n, ((i + 1) * BARS / n).max(i * BARS / n + 1));
        l[from..to.min(BARS)].iter().copied().max().unwrap_or(0) as f32 / 255.
    }).collect()
}
/// Draws it into `b`. `still`: a sample, for the settings
pub fn draw(a: &mut App, ui: &mut Ui, b: R, style: &str, c: Col, still: bool) {
    if !still && !ui.c.mute {
        a.s.wave.at.insert(ui.win, b);
    }
    const SAMPLE: [u8; BARS] = [90, 150, 220, 180, 120, 200, 240, 160, 90, 130, 190, 230, 150, 100, 170, 210, 140, 80, 120, 160, 110, 70, 90, 50];
    let step = if b.h > 40. { 11. } else { 4. };
    let n = ((b.w / step) as usize).clamp(4, BARS);
    let step = b.w / n as f32;
    let wide = (step * 0.62).max(2.);
    for_style(ui, b, style, c, &heights(if still { &SAMPLE } else { &a.s.wave.levels }, n), step, wide);
}
fn for_style(ui: &mut Ui, b: R, style: &str, c: Col, l: &[f32], step: f32, wide: f32) {
    if matches!(style, "line" | "fill") {
        let at = |i: usize| (b.x + step * (i as f32 + 0.5), b.bottom() - 1. - l[i] * (b.h - 2.));
        let mut p = tiny_skia::PathBuilder::new();
        p.move_to(b.x, b.bottom() - 1.);
        let mut last = (b.x, b.bottom() - 1.);
        for q in (0..l.len()).map(at).chain([(b.right(), b.bottom() - 1.)]) {
            let mid = (last.0 + q.0) / 2.;
            p.cubic_to(mid, last.1, mid, q.1, q.0, q.1);
            last = q;
        }
        let Some(p) = p.finish() else { return };
        if style == "fill" { ui.c.path(&p, c) } else { ui.c.stroke(&p, 1.6, c) }
        return;
    }
    for (i, k) in l.iter().enumerate() {
        let x = b.x + step * i as f32 + (step - wide) / 2.;
        let h = (k * b.h).max(2.);
        match style {
            "mirror" => ui.c.rect(r(x, b.cy() - h / 2., wide, h), wide / 2., c),
            "dots" => {
                let d = wide + 1.5;
                let n = (b.h / d) as usize;
                for j in 0..((k * n as f32).ceil() as usize).clamp(1, n.max(1)) {
                    ui.c.rect(r(x, b.bottom() - d * (j + 1) as f32, wide, wide), wide / 2., c.a(1. - 0.5 * j as f32 / n.max(1) as f32));
                }
            }
            _ => ui.c.rect(r(x, b.bottom() - h, wide, h), (wide / 2.).min(3.), c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fewer_bars() {
        let mut l = [0; BARS];
        l[3] = 255;
        assert_eq!(heights(&l, 6), [1., 0., 0., 0., 0., 0.]);
        assert_eq!(heights(&l, BARS)[3], 1.);
    }
}
