//! How the anime characters are drawn: as SVG, put together from hair, face, clothes and pose
use crate::gfx::Col;

pub struct Who {
    pub id: &'static str,
    pub name: &'static str,
    hair: u32,
    eyes: u32,
    cloth: u32,
    trim: u32,
    /// Hair and ears: "tails", "long", "cat", "fox", "short", "bun", "pony", "hime"
    head: &'static str,
    /// "" for those that are only a bust
    outfit: &'static str,
}
const fn who(id: &'static str, name: &'static str, hair: u32, eyes: u32, cloth: u32, trim: u32, head: &'static str, outfit: &'static str) -> Who {
    Who { id, name, hair, eyes, cloth, trim, head, outfit }
}
/// Head and shoulders
pub const BUSTS: [Who; 6] = [
    who("yuki", "Yuki", 0xb9cdf2, 0x4a7fe0, 0x5b6ee1, 0, "tails", ""),
    who("hana", "Hana", 0xf7a8c4, 0xd6457f, 0xffffff, 0, "long", ""),
    who("kuro", "Kuro", 0x34344a, 0xe0a526, 0x8b5cf6, 0, "cat", ""),
    who("momo", "Momo", 0xf29a4a, 0x3f9b63, 0xc8413b, 0, "fox", ""),
    who("sora", "Sora", 0x3f7fc4, 0x1fa6a0, 0x2f3b52, 0, "short", ""),
    who("mint", "Mint", 0x7fdcc4, 0x7a52c7, 0x39404f, 0, "bun", ""),
];
/// From head to foot
pub const CHIBIS: [Who; 9] = [
    who("mochi", "Mochi", 0xc7b2ee, 0x2f9e8f, 0xa9dfcd, 0xffffff, "short", "hoodie"),
    who("aiko", "Aiko", 0x6b4a3a, 0xc9803a, 0xffffff, 0x2c4a86, "pony", "sailor"),
    who("rin", "Rin", 0xf3d27a, 0x3f7fd0, 0x2f2f3c, 0xffffff, "tails", "maid"),
    who("neko", "Neko", 0x4a4660, 0x55b36b, 0xf4b6cc, 0xffffff, "cat", "hoodie"),
    who("sakura", "Sakura", 0xf2a3bf, 0xb8447c, 0xe8708f, 0xfff0c2, "hime", "kimono"),
    who("inari", "Inari", 0xf4f0ea, 0xd98a1f, 0xffffff, 0xd0402f, "fox", "miko"),
    who("luna", "Luna", 0x8d6bd1, 0xe0b23a, 0x39305e, 0xf2c14e, "long", "witch"),
    who("ren", "Ren", 0x3a4152, 0x4b83c9, 0x34436b, 0xc8413b, "short", "blazer"),
    who("melody", "Melody", 0x6fd6cf, 0xe0568f, 0xff9ac1, 0xffffff, "bun", "idol"),
];
/// Known from anime and games, drawn from memory in the same manner
pub const FAMOUS: [Who; 12] = [
    who("luffy", "Luffy", 0x23232b, 0x3a2a22, 0xd6382f, 0xf2c14e, "short", "pirate"),
    who("zoro", "Zoro", 0x5fae6b, 0x3b3b3b, 0x2f6b46, 0xb5333a, "crop", "sword"),
    who("nami", "Nami", 0xf08a34, 0x8a4b22, 0xffffff, 0xe8792b, "long", "stripes"),
    who("naruto", "Naruto", 0xf7cf3f, 0x2f86d6, 0xf0862a, 0x23263a, "spiky", "ninja"),
    who("sasuke", "Sasuke", 0x2b2d42, 0x2a2a33, 0x33457d, 0xf2f2f2, "duck", "collar"),
    who("kakashi", "Kakashi", 0xd3d8de, 0x3b3b44, 0x2b3350, 0x5f7f5a, "silver", "vest"),
    who("goku", "Goku", 0x26262e, 0x23232b, 0xf0762a, 0x2f55b0, "goku", "gi"),
    who("tanjiro", "Tanjiro", 0x5b2a2e, 0xa5403f, 0x2c2f3a, 0x3f9c74, "spiky", "haori"),
    who("nezuko", "Nezuko", 0x2d2430, 0xe58ab0, 0xf2a7c0, 0x5a3d35, "hime", "kimono"),
    who("gojo", "Gojo", 0xf1f4fa, 0x6cc6f2, 0x25263c, 0x25263c, "gojo", "uniform"),
    who("miku", "Miku", 0x45c8c8, 0x2fa8b8, 0xb9c0c8, 0x35b5b5, "miku", "idol39"),
    who("anya", "Anya", 0xf5a8b8, 0x3fa66a, 0x25252e, 0xf2c14e, "short", "school"),
];
pub fn find(id: &str) -> &'static Who {
    BUSTS.iter().chain(&CHIBIS).chain(&FAMOUS).find(|w| w.id == id).unwrap_or(&BUSTS[0])
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Mood {
    Open,
    Blink,
    Happy,
    Asleep,
    Talk,
    Wow,
    Pout,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Pose {
    Stand,
    /// The hand goes to and fro
    Wave(bool),
    Jump,
    Sit,
    /// Taken by the pointer
    Held,
    /// Which foot is up, and whether it goes to the left
    Walk(bool, bool),
}
const EDGE: &str = "stroke-width='2.8' stroke-linejoin='round'";
const DARK: &str = "#2a2030";

/// Spikes around the head: where each points (degrees, 0 is up, clockwise) and how far it goes
fn burst(tips: &[(f32, f32)]) -> String {
    let at = |deg: f32, far: f32| { let a = deg.to_radians(); (100. + a.sin() * far, 88. - a.cos() * far) };
    let mut d = String::new();
    for (i, (deg, far)) in tips.iter().enumerate() {
        let before = if i == 0 { deg - 16. } else { (tips[i - 1].0 + deg) / 2. };
        let after = tips.get(i + 1).map_or(deg + 16., |t| (t.0 + deg) / 2.);
        let (b, t, e) = (at(before, 78.), at(*deg, *far), at(after, 78.));
        // Full on one side and hollow on the other, as a lock of hair falls
        let (c1, c2) = (at(before + (deg - before) * 0.45, 78. + (far - 78.) * 0.62), at(deg + (after - deg) * 0.3, 78. + (far - 78.) * 0.2));
        d += &format!("{}{:.1} {:.1}Q{:.1} {:.1} {:.1} {:.1}Q{:.1} {:.1} {:.1} {:.1}", if i == 0 { "M" } else { "L" }, b.0, b.1, c1.0, c1.1, t.0, t.1, c2.0, c2.1, e.0, e.1);
    }
    d + "L150 150L50 150Z"
}
/// The hair before the face: its outline, the shaded locks, and the lines between them
fn fringe(kind: &str) -> [&'static str; 3] {
    match kind {
        "spiky" | "crop" => [
            "M32 114C18 52 54 16 100 16C146 16 182 52 168 114C163 105 159 95 157 84C155 97 149 106 140 112C142 99 139 86 132 74C128 89 121 99 110 106C112 93 109 81 102 71C98 87 89 99 76 106C80 93 77 83 72 74C68 89 60 101 49 107C51 97 49 90 46 84C44 97 39 107 32 114Z",
            "M132 74C128 89 121 99 110 106C120 90 124 74 122 56Z M102 71C98 87 89 99 76 106C88 90 94 72 92 54Z M72 74C68 89 60 101 49 107C59 92 65 76 66 58Z M157 84C155 97 149 106 140 112C149 97 151 82 148 64Z",
            "M132 74C130 62 126 50 120 40M102 71C101 58 99 46 96 36M72 74C73 62 76 50 82 40M157 84C155 70 150 56 142 46",
        ],
        "goku" => [
            "M34 112C22 52 56 20 100 20C144 20 178 52 166 112C161 98 155 84 148 71C145 83 139 90 129 92C130 81 126 72 120 64C116 84 107 99 91 106C96 91 94 78 88 67C84 81 76 91 65 94C66 83 62 76 58 70C50 84 41 98 34 112Z",
            "M120 64C116 84 107 99 91 106C104 90 110 70 108 48Z M88 67C84 81 76 91 65 94C76 81 80 66 80 50Z M148 71C145 83 139 90 129 92C137 80 140 66 138 50Z",
            "M120 64C118 54 114 44 110 36M88 67C87 56 88 46 90 38M148 71C144 58 138 48 130 40",
        ],
        "duck" => [
            "M28 116C12 50 50 10 100 10C150 10 188 50 172 116C171 134 166 148 157 158C158 134 154 108 141 86C126 76 113 70 103 58C95 72 78 80 59 86C46 108 42 134 43 158C34 148 29 134 28 116Z",
            "M141 86C126 76 113 70 103 58C116 62 134 66 146 70C158 92 164 126 157 158C158 134 154 108 141 86Z M59 86C46 108 42 134 43 158C38 128 42 98 52 76Z",
            "M103 58C103 42 102 28 100 14M80 66C84 50 88 36 92 24M124 64C120 50 114 36 108 24",
        ],
        "silver" | "gojo" => [
            "M36 102C26 52 56 22 100 22C144 22 174 52 164 102C160 88 153 77 143 69C135 77 126 76 117 65C110 77 99 80 90 69C81 79 70 79 61 69C49 76 41 89 36 102Z",
            "M143 69C135 77 126 76 117 65C124 66 134 60 138 46Z M90 69C81 79 70 79 61 69C72 70 82 62 86 46Z",
            "M117 65C117 52 118 42 122 32M90 69C88 56 86 44 86 34M143 69C143 58 142 48 138 40M61 69C61 58 63 50 68 42",
        ],
        _ => [
            "M28 118C12 50 50 10 101 10C152 10 189 50 172 118C172 133 167 146 159 155C159 136 155 115 148 97C146 106 140 113 131 117C134 102 131 87 124 73C120 93 109 108 93 115C98 99 97 86 92 73C84 93 71 106 57 111C60 100 58 91 54 83C48 104 44 133 42 155C33 146 28 133 28 118Z",
            "M124 73C120 93 109 108 93 115C107 97 114 76 112 50Z M92 73C84 93 71 106 57 111C71 95 80 75 82 52Z M148 97C146 106 140 113 131 117C141 101 143 82 139 58Z M54 83C48 104 44 133 42 155C36 130 40 96 50 66Z",
            "M124 73C122 54 116 36 107 20M92 73C92 54 95 36 101 20M54 83C54 64 62 44 76 28M148 97C149 76 143 50 130 32",
        ],
    }
}
/// An eye whose outer corner is at the right; `boy`: lower, and without the long lash
fn eye_open(c: Col, boy: bool) -> String {
    let h = |c: Col| format!("#{:06x}", c.to_hex());
    let (dark, light) = (h(c.mix(Col::BLACK, 0.55)), h(c.mix(Col::WHITE, 0.5)));
    let lash = if boy { "M-18-3C-14-18 12-20 18-5L19 1C12-12-10-12-16 2Z" } else { "M-18 0C-16-21 12-24 18-7L25-11C24-4 21-1 18 4C14-13-11-14-15 4Z" };
    let low = if boy { 0.84 } else { 1. };
    format!("<g transform='scale(1 {low})'><path d='M-16 2C-16-19 17-19 17 2C17 21-15 21-16 2Z' fill='#fff'/><ellipse cx='1' cy='1' rx='13' ry='17.5' fill='{dark}'/><ellipse cx='1' cy='5' rx='11.5' ry='13' fill='{}'/><ellipse cx='1' cy='11' rx='8.5' ry='6.5' fill='{light}'/><ellipse cx='1' cy='0' rx='5.5' ry='8' fill='#1b1420'/><path d='M-12-6C-9-14 11-14 14-6C8-9-6-9-12-6Z' fill='#1b1420' opacity='.45'/><circle cx='-4.5' cy='-7' r='5.2' fill='#fff'/><circle cx='6.5' cy='8.5' r='2.7' fill='#fff'/><circle cx='-5' cy='11' r='1.5' fill='#fff' opacity='.9'/></g><path d='{lash}' fill='{DARK}'/><path d='M7 {}Q13 {} 16 {}' fill='none' stroke='{DARK}' stroke-width='1.8' stroke-linecap='round'/>", h(c), 19. * low, 18. * low, 13. * low)
}
const BOYS: [&str; 9] = ["sora", "ren", "luffy", "zoro", "naruto", "sasuke", "kakashi", "goku", "tanjiro"];

/// What is behind the body, and what is before it: hair and ears, then face and fringe
fn head(w: &Who, mood: Mood, music: bool) -> (String, String) {
    let h = |c: Col| format!("#{:06x}", c.to_hex());
    let (hair, eye) = (Col::hex(w.hair), Col::hex(w.eyes));
    // Shade and light lean to blue and to white; black hair would lose its shape in pure black.
    let (dark, deep) = (h(hair.mix(Col::hex(0x2a1c4a), 0.28)), h(hair.mix(Col::hex(0x2a1c4a), 0.42)));
    let (light, line) = (h(hair.mix(Col::WHITE, 0.62)), h(hair.mix(Col::hex(0x1c1024), 0.74)));
    let (hair, cloth) = (h(hair), h(Col::hex(if w.outfit.is_empty() { w.cloth } else { w.trim })));
    let pen = "stroke-width='2.6' stroke-linejoin='round'";
    let twice = |d: &str| format!("<g>{d}</g><g transform='matrix(-1 0 0 1 200 0)'>{d}</g>");
    let bob = "<path d='M26 88C8 128 10 158 26 176C32 174 36 170 38 166C42 174 52 180 62 178C68 174 72 168 74 160H126C128 168 132 174 138 178C148 180 158 174 162 166C164 170 168 174 174 176C190 158 192 128 174 88Z'/>";
    let bob = if BOYS.contains(&w.id) { "<path d='M30 88C20 120 24 146 36 164C42 160 45 156 47 150C50 158 54 163 60 166H140C146 163 150 158 153 150C155 156 158 160 164 164C176 146 180 120 170 88Z'/>" } else { bob };
    // The ground of them in the shade, the tips in the light
    let spikes = |l: &[(f32, f32)]| format!("<path fill='{hair}' d='{}'/><ellipse cx='100' cy='92' rx='79' ry='76' fill='{dark}' stroke='none' opacity='.8'/>", burst(l));
    let back = match w.head {
        "tails" => bob.to_string() + &twice(&format!("<path fill='{hair}' d='M46 56C16 48-8 94-2 188C5 183 9 176 11 168C14 186 22 198 32 204C32 190 34 180 38 172C44 140 46 112 58 82Z'/><path fill='{dark}' stroke='none' d='M46 62C28 92 24 140 31 198C22 190 16 178 13 160C10 120 22 84 46 62Z'/><circle cx='45' cy='66' r='9' fill='{cloth}'/>")),
        "miku" => twice(&format!("<path fill='{hair}' d='M44 54C8 40-10 100-4 252C6 246 12 238 14 228C18 240 26 250 36 254C34 220 40 180 46 150C50 124 52 104 58 82Z'/><path fill='{dark}' stroke='none' d='M44 60C24 96 22 170 34 248C24 240 18 230 15 214C8 150 14 92 44 60Z'/><rect x='32' y='50' width='17' height='26' rx='4' fill='#2b2f36' stroke='#e0457b'/>")),
        "pony" => format!("{bob}<path fill='{hair}' d='M146 34C186 14 212 66 198 128C194 150 188 166 176 178C176 166 174 158 170 152C166 164 160 170 152 174C162 134 160 92 136 62Z'/><path fill='{dark}' stroke='none' d='M150 50C176 74 182 120 171 150C166 162 160 169 153 173C163 134 162 90 150 50Z'/><circle cx='149' cy='44' r='9' fill='{cloth}'/>"),
        "hime" | "long" | "fox" => "<path d='M26 86C6 134 0 194 12 246C22 241 29 233 33 223C35 238 43 249 54 254C60 243 63 232 63 218H137C137 232 140 243 146 254C157 249 165 238 167 223C171 233 178 241 188 246C200 194 194 134 174 86Z'/>".into(),
        "bun" => bob.to_string() + &twice(&format!("<circle cx='42' cy='28' r='24' fill='{hair}'/><path d='M26 24C32 14 46 12 54 20M30 38C38 44 50 42 56 34' fill='none' stroke-width='1.8'/>")),
        "spiky" => spikes(&[(-122., 97.), (-98., 104.), (-74., 106.), (-50., 114.), (-28., 110.), (-6., 116.), (18., 112.), (40., 118.), (62., 109.), (86., 105.), (112., 98.)]),
        "duck" => spikes(&[(-124., 97.), (-102., 103.), (-80., 104.), (-60., 110.), (-40., 100.), (38., 103.), (58., 112.), (80., 105.), (102., 103.), (124., 97.)]),
        "goku" => spikes(&[(-112., 102.), (-84., 102.), (-56., 121.), (-26., 118.), (4., 110.), (34., 128.), (62., 115.), (90., 102.), (114., 100.)]),
        "silver" => spikes(&[(-104., 94.), (-82., 100.), (-58., 106.), (-34., 108.), (-10., 114.), (14., 122.), (36., 128.), (58., 117.), (82., 104.), (104., 95.)]),
        "gojo" => spikes(&[(-88., 93.), (-64., 103.), (-44., 112.), (-26., 116.), (-8., 122.), (10., 120.), (28., 118.), (48., 111.), (68., 102.), (92., 93.)]),
        "crop" => spikes(&[(-114., 88.), (-92., 92.), (-70., 93.), (-50., 95.), (-30., 94.), (-10., 97.), (10., 95.), (30., 97.), (50., 94.), (70., 94.), (92., 92.), (114., 88.)]),
        _ => bob.into(),
    };
    let ears = match w.head {
        "cat" | "fox" => {
            let y = if w.head == "fox" { -16 } else { -4 };
            twice(&format!("<path d='M28 66C24 40 24 16 30 {y}C52 2 72 14 84 30Z' fill='{hair}' stroke='{line}' {pen}/><path d='M38 50C35 34 35 22 38 {}C52 16 62 24 70 34Z' fill='#ffb9c6'/><path d='M44 52L40 34L54 44L54 30L64 40Z' fill='{light}' opacity='.8'/>", y + 16))
        }
        _ => String::new(),
    };
    let boy = BOYS.contains(&w.id);
    // Drawn for the right one; the left is its mirror, with the light on the same side.
    let arc = |d: &str| format!("<path d='{d}' fill='none' stroke='{DARK}' stroke-width='4' stroke-linecap='round'/>");
    let one = |left: bool| {
        let shut = "M-15-2Q0 13 16-3M14 1L19 5M9 4L12 9";
        let e = match mood {
            _ if w.id == "zoro" && !left => arc("M-14 2Q0 10 14 2"),
            Mood::Open | Mood::Talk | Mood::Pout => eye_open(eye, boy),
            Mood::Wow => format!("<circle r='16' fill='#fff' stroke='{DARK}' stroke-width='3'/><circle r='5' fill='{}'/>", h(eye.mix(Col::BLACK, 0.4))),
            Mood::Happy => arc("M-15 6Q0-16 16 5"),
            _ => arc(shut),
        };
        let brow = match mood { Mood::Pout => "M-15-27L13-34", Mood::Wow | Mood::Happy => "M-11-35Q3-41 14-34", _ => "M-12-30Q3-36 15-29" };
        let brow = format!("<path d='{brow}' fill='none' stroke='{line}' stroke-width='{}' stroke-linecap='round'/>", if boy { 3.4 } else { 2.2 });
        let (x, flip) = if left { (68, -1) } else { (132, 1) };
        (format!("<g transform='translate({x} 121) scale({flip} 1)'>{e}</g>"), format!("<g transform='translate({x} 121) scale({flip} 1)' opacity='.75'>{brow}</g>"))
    };
    let (l, r) = (one(true), one(false));
    let mouth = match mood {
        Mood::Happy | Mood::Talk => "<path d='M90 143Q100 147 110 143C110 153 106 159 100 159C94 159 90 153 90 143Z' fill='#b5394c' stroke='#6b2a30' stroke-width='2' stroke-linejoin='round'/><path d='M94 155Q100 150 106 155Q100 160 94 155Z' fill='#ff8f9c'/>".into(),
        Mood::Asleep => "<ellipse cx='100' cy='149' rx='4' ry='3.4' fill='#b3485a' stroke='#6b2a30' stroke-width='1.6'/>".into(),
        Mood::Wow => "<ellipse cx='100' cy='150' rx='5.5' ry='7' fill='#b5394c' stroke='#6b2a30' stroke-width='2'/>".into(),
        _ => format!("<path d='{}' fill='none' stroke='#6b2a30' stroke-width='2.4' stroke-linecap='round' stroke-linejoin='round'/>", if mood == Mood::Pout { "M92 151Q100 143 108 151" } else if boy { "M92 146Q100 151 108 146" } else { "M90 145Q95 151 100 146Q105 151 110 145" }),
    };
    let phones = if music { "<path d='M24 100C10-14 190-14 176 100' fill='none' stroke='#2b2b34' stroke-width='9'/><g fill='#ff5c8a' stroke='#2b2b34' stroke-width='3'><rect x='12' y='92' width='24' height='46' rx='11'/><rect x='164' y='92' width='24' height='46' rx='11'/></g>" } else { "" };
    let sleep = if mood == Mood::Asleep { "<path d='M168 26h14l-14 16h14M188 2h10l-10 12h10' fill='none' stroke='#8fa8ff' stroke-width='4' stroke-linecap='round' stroke-linejoin='round'/>" } else { "" };
    let blush = if matches!(mood, Mood::Happy | Mood::Pout) { ".75" } else { ".5" };
    let [front, shade, strands] = fringe(w.head);
    let (mask, marks) = marks(w.id);
    let ahoge = if matches!(w.head, "short" | "long" | "bun" | "pony" | "cat") && !matches!(w.id, "luffy" | "luna" | "nami") { format!("<path d='M96 14C90-4 104-18 122-13C111-9 107 0 110 13Z' fill='{hair}' stroke='{line}' {pen}/>") } else { String::new() };
    let face = "M38 88C33 114 36 137 55 152C71 164 88 168 100 168C112 168 129 164 145 152C164 137 167 114 162 88C152 40 48 40 38 88Z";
    (format!("<g fill='{dark}' stroke='{line}' {pen}>{back}</g>{ears}"),
    format!("<clipPath id='f'><path d='{face}'/></clipPath><path d='{face}' fill='#fff0e6' stroke='#7a4a48' stroke-width='2.6'/>\
<g clip-path='url(#f)'><path d='{front}' transform='translate(0 8)' fill='#f7c4b6'/><path d='M40 140C60 168 140 168 160 140V172H40Z' fill='#fbd9cb' opacity='.7'/></g>\
<g opacity='{blush}'><ellipse cx='52' cy='145' rx='12' ry='6.5' fill='#ff9aa8'/><ellipse cx='148' cy='145' rx='12' ry='6.5' fill='#ff9aa8'/></g><path d='M47 147l3-5M53 148l3-5M142 148l3-5M148 147l3-5' stroke='#e8687c' stroke-width='1.6' stroke-linecap='round' opacity='.8'/>\
{}{}{mouth}<g transform='translate(-5 -5) scale(1.05 1.01)'>{mask}</g>{ahoge}\
<path d='{front}' fill='{hair}' stroke='{line}' {pen}/><path d='{shade}' fill='{deep}' opacity='.55'/><path d='{strands}' fill='none' stroke='{line}' stroke-width='1.7' stroke-linecap='round' opacity='.6'/>\
<path d='M42 62C48 44 60 33 76 28C69 36 65 44 63 54C59 48 57 60 53 53C51 60 46 56 42 62Z M88 25C102 21 118 24 130 31C123 32 120 37 119 45C114 38 111 46 107 37C102 44 97 32 88 34Z' fill='{light}' opacity='.75'/>\
{}{}<g transform='translate(-18 -13) scale(1.18 1.06)'>{marks}</g>{phones}{sleep}", l.0, r.0, l.1, r.1))
}
/// What one is known by: under the fringe, and over it
fn marks(id: &str) -> (&'static str, &'static str) {
    match id {
        "luffy" => ("<path d='M118 149H136M123 145V153M130 145V153' stroke='#8a3a48' stroke-width='2.5' stroke-linecap='round'/>",
            "<path d='M52 48C52 4 148 4 148 48Z' fill='#f0cf6a' stroke='#6b4d17' stroke-width='3'/><path d='M50 36Q100 22 150 36L152 52H48Z' fill='#d6382f' stroke='#6b4d17' stroke-width='2.5'/><path d='M4 62Q50 40 100 42Q150 40 196 62Q150 76 100 68Q50 76 4 62Z' fill='#f5da80' stroke='#6b4d17' stroke-width='3' stroke-linejoin='round'/><path d='M24 60Q100 46 176 60' fill='none' stroke='#c79a3c' stroke-width='2'/>"),
        "zoro" => ("<path d='M126 100V148' stroke='#a8604f' stroke-width='3.5' stroke-linecap='round'/>", "<path d='M158 136v11M163 134v11M168 131v11' stroke='#f2c14e' stroke-width='4' stroke-linecap='round'/>"),
        "naruto" => ("<path d='M50 136L66 139M50 145L66 146M53 154L67 153M150 136L134 139M150 145L134 146M147 154L133 153' stroke='#7a4a3a' stroke-width='2.8' stroke-linecap='round'/>", BAND),
        "kakashi" => ("<path d='M49 143Q74 147 100 139Q126 147 151 143C142 161 122 171 100 172C78 171 58 161 49 143Z' fill='#2b3350' stroke='#171b2b' stroke-width='2.5'/>",
            "<path d='M40 66Q100 38 162 66L160 142Q138 148 114 126Q84 88 40 90Z' fill='#2b3350' stroke='#171b2b' stroke-width='3' stroke-linejoin='round'/><path d='M64 60Q100 46 136 62L134 86Q100 68 66 80Z' fill='#cbd2da' stroke='#59606b' stroke-width='2.5'/><path d='M94 67a6 4.5 0 1 1 7 5q-5 0-4-4M108 66l9-2v8' fill='none' stroke='#59606b' stroke-width='2.5'/>"),
        "tanjiro" => ("", "<path d='M120 62Q136 62 142 78Q136 90 126 84Q116 74 120 62Z' fill='#9c3a36'/><g fill='#fff' stroke='#4a2a2a' stroke-width='2'><rect x='30' y='130' width='14' height='26' rx='2'/><rect x='156' y='130' width='14' height='26' rx='2'/></g><circle cx='37' cy='138' r='4.5' fill='#d0402f'/><circle cx='163' cy='138' r='4.5' fill='#d0402f'/>"),
        "nezuko" => ("<path d='M48 142L74 150M152 142L126 150' stroke='#d0402f' stroke-width='5'/><rect x='70' y='143' width='60' height='15' rx='7' fill='#8fbf5a' stroke='#3f6b2a' stroke-width='2.5'/><path d='M88 143V158M112 143V158' stroke='#3f6b2a' stroke-width='3'/>",
            "<path d='M146 52L126 38V64Z M146 52L170 42V68Z' fill='#f58ab0' stroke='#8a3a5a' stroke-width='2.5' stroke-linejoin='round'/><circle cx='146' cy='52' r='5' fill='#f58ab0' stroke='#8a3a5a' stroke-width='2'/>"),
        "gojo" => ("<path d='M45 102Q100 92 155 102L153 140Q100 150 47 140Z' fill='#16161f' stroke='#000' stroke-width='2'/>", ""),
        "anya" => ("", "<g stroke='#5a4316' stroke-width='2.5' stroke-linejoin='round'><path d='M36 66L30 26L66 42Z M164 66L170 26L134 42Z' fill='#25252e'/><path d='M34 70L40 60L70 38L68 48Z M166 70L160 60L130 38L132 48Z' fill='#f2c14e'/></g>"),
        _ => ("", ""),
    }
}
/// The headband of a ninja
const BAND: &str = "<path d='M39 92Q100 62 161 92L163 66Q100 36 37 66Z' fill='#23305c' stroke='#141b36' stroke-width='3' stroke-linejoin='round'/><path d='M66 78Q100 65 134 78V56Q100 44 66 56Z' fill='#cbd2da' stroke='#59606b' stroke-width='2.5'/><path d='M94 63a6 4.5 0 1 1 7 5q-5 0-4-4M108 62l9-2v8' fill='none' stroke='#59606b' stroke-width='2.5'/>";
/// 200 by 224
pub fn bust(w: &Who, mood: Mood, music: bool) -> String {
    let (back, front) = head(w, mood, music);
    let line = format!("#{:06x}", Col::hex(w.hair).mix(Col::BLACK, 0.62).to_hex());
    let (cloth, cloth_dark) = (Col::hex(w.cloth).to_hex(), Col::hex(w.cloth).mix(Col::BLACK, 0.22).to_hex());
    format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 200 224'><g transform='translate(11 19) scale(.89)'>{back}</g>\
<path d='M54 224C54 186 74 172 100 172C126 172 146 186 146 224Z' fill='#{cloth:06x}' stroke='{line}' stroke-width='3'/><path d='M80 176L100 200L120 176L112 170H88Z' fill='#{cloth_dark:06x}'/><path d='M88 164V174Q100 186 112 174V164Z' fill='#f7c4b6'/>\
<g transform='translate(11 19) scale(.89)'>{front}</g></svg>")
}
/// 200 by 284, standing on the lower edge
pub fn chibi(w: &Who, mood: Mood, pose: Pose, music: bool) -> String {
    let c = |h: u32| format!("#{h:06x}");
    let shade = |h: u32, k: f32| c(Col::hex(h).mix(Col::BLACK, k).to_hex());
    let (cloth, trim, line, skin) = (c(w.cloth), c(w.trim), c(Col::hex(w.hair).mix(Col::hex(0x1c1024), 0.76).to_hex()), "#ffe9dd".to_string());
    let deep = shade(w.cloth, 0.14);
    let (back, front) = head(w, mood, music);
    let sit = pose == Pose::Sit;
    // An arm or a leg: a thick line with an edge
    let limb = |d: &str, col: &str, t: f32| format!("<path d='{d}' fill='none' stroke='{line}' stroke-width='{}' stroke-linecap='round' stroke-linejoin='round'/><path d='{d}' fill='none' stroke='{col}' stroke-width='{t}' stroke-linecap='round' stroke-linejoin='round'/>", t + 5.);
    let (sleeve, sock, shoe) = match w.outfit {
        "sailor" => (cloth.clone(), "#ffffff".into(), "#5a3a2c".into()),
        "maid" => (cloth.clone(), "#ffffff".into(), "#25252e".into()),
        "hoodie" => (cloth.clone(), skin.clone(), "#ffffff".into()),
        "kimono" => (cloth.clone(), "#ffffff".into(), "#b5483f".into()),
        "miko" => (cloth.clone(), "#ffffff".into(), "#a8402f".into()),
        "witch" => (cloth.clone(), "#57487f".into(), "#2a2440".into()),
        "blazer" => (cloth.clone(), "#4a4f5e".into(), "#3a2a22".into()),
        "pirate" => (cloth.clone(), skin.clone(), "#b98a4a".into()),
        "sword" => (cloth.clone(), "#26382f".into(), "#1f1f26".into()),
        "stripes" => (skin.clone(), skin.clone(), "#8a5a33".into()),
        "ninja" => (cloth.clone(), cloth.clone(), "#23305c".into()),
        "collar" => (cloth.clone(), skin.clone(), "#23305c".into()),
        "vest" | "uniform" | "haori" => (if w.outfit == "haori" { trim.clone() } else { cloth.clone() }, cloth.clone(), "#1c1f2c".into()),
        "gi" => (skin.clone(), cloth.clone(), "#23407f".into()),
        "idol39" => ("#2b2f36".into(), "#2b2f36".into(), "#2b2f36".into()),
        "school" => (cloth.clone(), "#ffffff".into(), "#25252e".into()),
        _ => (skin.clone(), "#ffffff".into(), cloth.clone()),
    };
    let robe = matches!(w.outfit, "kimono" | "miko");
    let foot = |x: f32, y: f32, rx: f32, ry: f32| format!("<ellipse cx='{x}' cy='{y}' rx='{rx}' ry='{ry}' fill='{shoe}' stroke='{line}' stroke-width='3'/>");
    let leg = |d: &str| limb(d, &sock, 12.);
    let legs = match pose {
        // Soles to the front
        Pose::Sit => leg("M86 246L78 252") + &leg("M114 246L122 252") + &foot(75., 253., 12., 11.) + &foot(125., 253., 12., 11.),
        Pose::Jump => leg("M91 204L82 226L92 236") + &leg("M109 204L120 224L110 236") + &foot(94., 238., 11., 6.5) + &foot(108., 240., 11., 6.5),
        Pose::Held => leg("M90 204L84 238") + &leg("M110 204L118 236") + &foot(81., 243., 8., 10.) + &foot(121., 241., 8., 10.),
        Pose::Walk(o, _) => {
            let (l, r) = if o { (0., 9.) } else { (9., 0.) };
            leg(&format!("M90 204L{} {}", 88. + l * 0.8, 246. - l)) + &leg(&format!("M110 204L{} {}", 108. + r * 0.8, 246. - r)) + &foot(89. + l, 253. - l, 12., 7.5) + &foot(113. + r, 253. - r, 12., 7.5)
        }
        _ => leg("M90 204V246") + &leg("M110 204V246") + &foot(87., 253., 12., 7.5) + &foot(113., 253., 12., 7.5),
    };
    // The arm with a hand at its end; wide sleeves hang from it
    let arm = |x: f32, y: f32, cx: f32, cy: f32, hx: f32, hy: f32| {
        let hand = format!("<circle cx='{hx}' cy='{hy}' r='6.5' fill='{skin}' stroke='{line}' stroke-width='2.5'/>");
        let wide = if robe { format!("<path d='M{x} {}L{hx} {}L{} {}Q{cx} {} {x} {}Z' fill='{sleeve}' stroke='{line}' {EDGE}/>", y - 6., hy - 6., hx + (hx - 100.).signum() * 2., hy + 20., cy + 26., y + 12.) } else { String::new() };
        hand + &wide + &limb(&format!("M{x} {y}Q{cx} {cy} {} {}", hx + (x - hx) * 0.18, hy + (y - hy) * 0.18), &sleeve, 10.)
    };
    let left = match pose { Pose::Jump => arm(84., 154., 54., 164., 38., 130.), Pose::Held => arm(85., 152., 66., 160., 58., 184.), Pose::Sit => arm(85., 152., 72., 172., 86., 188.), _ => arm(85., 152., 70., 166., 66., 186.) };
    let right = match pose {
        Pose::Wave(o) => if o { arm(116., 154., 146., 164., 160., 128.) } else { arm(116., 154., 150., 164., 172., 136.) },
        Pose::Walk(o, _) => { let k = if o { 0. } else { 12. }; arm(115., 152., 132., 164., 142. - k, 180. + k / 2.) },
        Pose::Jump => arm(116., 154., 146., 164., 162., 130.), Pose::Held => arm(115., 152., 134., 160., 142., 184.), Pose::Sit => arm(115., 152., 128., 172., 114., 188.), _ => arm(115., 152., 130., 166., 134., 186.),
    };
    let (none, up) = (String::new(), matches!(pose, Pose::Wave(_) | Pose::Jump));
    let (left, left_up) = if pose == Pose::Jump { (none.clone(), left) } else { (left, none.clone()) };
    let (right, right_up) = if up { (none, right) } else { (right, none) };
    let top = format!("<path d='M82 140C80 158 79 172 76 188H124C121 172 120 158 118 140Q100 150 82 140Z' fill='{cloth}' stroke='{line}' {EDGE}/>");
    let skirt = |f: &str, hem: &str| format!("<path d='M78 180L60 210Q100 224 140 210L122 180Q100 188 78 180Z' fill='{f}' stroke='{line}' {EDGE}/>{hem}");
    let pleats = "<path d='M88 186L80 214M100 187V217M112 186L120 214' fill='none' stroke='#000' stroke-opacity='.22' stroke-width='2.5'/>";
    let shorts = |f: &str| format!("<path d='M80 184H120L122 216H102L100 202L98 216H78Z' fill='{f}' stroke='{line}' {EDGE}/>");
    let belt = |f: &str| format!("<path d='M77 177H123L124 189H76Z' fill='{f}' stroke='{line}' stroke-width='2.5'/>");
    let chest = |f: &str| format!("<path d='M90 144L100 176L110 144Q100 150 90 144Z' fill='{f}' stroke='{line}' stroke-width='2'/>");
    // The sides of an open coat
    let coat = |f: &str| format!("<path d='M84 141C74 162 68 190 66 {}L88 {}L93 146Z M116 141C126 162 132 190 134 {}L112 {}L107 146Z' fill='{f}' stroke='{line}' {EDGE}/>", if sit { 206 } else { 222 }, if sit { 208 } else { 226 }, if sit { 206 } else { 222 }, if sit { 208 } else { 226 });
    // A robe reaches the feet, or the ground when sitting
    let low = if sit { 212 } else { 242 };
    let gown = |f: &str| format!("<path d='M79 176L68 {low}Q100 {} 132 {low}L121 176Z' fill='{f}' stroke='{line}' {EDGE}/>", low + 8);
    let body = match w.outfit {
        "pirate" => format!("{}{top}<path d='M91 144L88 186H112L109 144Q100 150 91 144Z' fill='{skin}' stroke='{line}' stroke-width='2'/>{}<circle cx='88' cy='160' r='2' fill='{trim}'/><circle cx='88' cy='170' r='2' fill='{trim}'/>", shorts("#3f6fb5"), belt(&trim)),
        "sword" => format!("<path d='M70 184L22 204M72 190L28 216M74 196L38 228' stroke='#25252e' stroke-width='6' stroke-linecap='round'/><path d='M84 180L72 185M84 187L74 191M86 193L78 197' stroke='#f2f2f2' stroke-width='6' stroke-linecap='round'/>{}{top}{}{}", shorts("#26382f"), chest(&skin), belt(&trim)),
        "stripes" => format!("{top}<path d='M81 153Q100 160 119 153M79 164Q100 171 121 164M78 175Q100 182 122 175' fill='none' stroke='#3f7fd0' stroke-width='5'/>{}", skirt(&trim, "")),
        "ninja" => format!("{}{top}<path d='M82 140C80 152 80 158 79 164Q100 158 121 164C120 158 120 152 118 140Q100 150 82 140Z' fill='{trim}' stroke='{line}' stroke-width='2'/><path d='M100 148V188' stroke='#fff' stroke-width='3'/>", shorts(&cloth)),
        "collar" => format!("{}{top}<path d='M80 146L86 134L100 156L114 134L120 146L104 166H96Z' fill='{cloth}' stroke='{line}' {EDGE}/>", shorts(&trim)),
        "vest" => format!("{}{top}<path d='M83 142L79 188H121L117 142L108 146L100 156L92 146Z' fill='{trim}' stroke='{line}' {EDGE}/><path d='M100 156V188M84 164H94V174H84ZM106 164H116V174H106Z' fill='none' stroke='{line}' stroke-width='2'/>", shorts(&cloth)),
        "gi" => format!("{}{top}<path d='M88 142L100 168L112 142Q100 152 88 142Z' fill='{trim}' stroke='{line}' stroke-width='2'/>{}<path d='M108 186L112 204' stroke='{trim}' stroke-width='6' stroke-linecap='round'/>", shorts(&cloth), belt(&trim)),
        "haori" => format!("<defs><pattern id='c' width='16' height='16' patternUnits='userSpaceOnUse'><path d='M0 0H16V16H0Z' fill='{trim}'/><path d='M0 0H8V8H0ZM8 8H16V16H8Z' fill='#1c2a26'/></pattern></defs>{}{top}{}{}", shorts(&cloth), belt("#f2f2f2"), coat("url(#c)")),
        "uniform" => format!("{}{top}<path d='M84 146L86 134Q100 146 114 134L116 146Q100 158 84 146Z' fill='{cloth}' stroke='{line}' {EDGE}/><path d='M106 150V188' stroke='#4a4c6a' stroke-width='2.5'/>", shorts(&cloth)),
        "idol39" => format!("{top}{}{pleats}<path d='M62 209Q100 223 138 209' fill='none' stroke='{trim}' stroke-width='4'/><path d='M97 148H103L106 172L100 179L94 172Z' fill='{trim}' stroke='{line}' stroke-width='2'/>", skirt("#2b2f36", "")),
        "school" => format!("{top}{}<path d='M62 209Q100 223 138 209M77 180Q100 188 123 180' fill='none' stroke='{trim}' stroke-width='3.5'/><path d='M82 141L84 156L100 150L116 156L118 141Q100 150 82 141Z' fill='#fff' stroke='{line}' stroke-width='2'/><path d='M100 152L92 147V158Z M100 152L108 147V158Z' fill='#d2435f'/>", skirt(&cloth, "")),
        "sailor" => format!("{top}{}{pleats}<path d='M82 140L78 158L100 168L122 158L118 140Q100 150 82 140Z' fill='{trim}' stroke='{line}' stroke-width='2'/><path d='M100 164L86 158L88 174Z M100 164L114 158L112 174Z' fill='#e0445a' stroke='{line}' stroke-width='2' stroke-linejoin='round'/><circle cx='100' cy='165' r='4' fill='#e0445a'/>", skirt(&trim, "")),
        "maid" => format!("{top}{}<path d='M88 150L84 206Q100 214 116 206L112 150Q100 158 88 150Z' fill='{trim}' stroke='{line}' stroke-width='2.5'/><path d='M62 210Q70 220 78 214Q86 223 94 217Q100 224 106 217Q114 223 122 214Q130 220 138 210' fill='none' stroke='{trim}' stroke-width='4.5'/><path d='M100 151L89 145V158Z M100 151L111 145V158Z' fill='#d2435f' stroke='{line}' stroke-width='2' stroke-linejoin='round'/>", skirt(&cloth, "")),
        "hoodie" => format!("<path d='M80 140C76 160 72 186 70 208Q100 218 130 208C128 186 124 160 120 140Q100 154 80 140Z' fill='{cloth}' stroke='{line}' {EDGE}/><path d='M84 186H116L121 202H79Z' fill='{deep}' stroke='{line}' stroke-width='2'/><path d='M80 141Q100 164 120 141' fill='none' stroke='{deep}' stroke-width='7'/><path d='M94 156V172M106 156V170' stroke='{trim}' stroke-width='3' stroke-linecap='round'/><path d='M100 180l-4-5a3 3 0 0 1 4-3a3 3 0 0 1 4 3Z' fill='{trim}'/>"),
        "kimono" => format!("{}{top}<path d='M90 142L104 178M110 142L98 160' stroke='{trim}' stroke-width='5' fill='none'/><path d='M77 172H123L124 188H76Z' fill='{trim}' stroke='{line}' stroke-width='2.5'/><path d='M76 180H124' stroke='#d2435f' stroke-width='3'/><g fill='#fff' opacity='.85'><circle cx='82' cy='206' r='4'/><circle cx='112' cy='200' r='3'/><circle cx='118' cy='{}' r='4'/><circle cx='92' cy='{}' r='3'/></g>", gown(&cloth), low - 14, low - 10),
        "miko" => format!("{}{top}<path d='M90 142L102 170M110 142L99 160' stroke='{trim}' stroke-width='3.5' fill='none'/><path d='M77 173H123L124 184H76Z' fill='{trim}' stroke='{line}' stroke-width='2.5'/><path d='M90 186L86 {low}M110 186L114 {low}' stroke='#000' stroke-opacity='.2' stroke-width='2.5'/><path d='M100 178L90 172V186Z M100 178L110 172V186Z M97 180L94 198M103 180L106 198' fill='#fff' stroke='#fff' stroke-width='2.5' stroke-linejoin='round'/>", gown(&trim)),
        "witch" => format!("{top}{}<path d='M80 142C62 160 58 184 62 200L82 172Z M120 142C138 160 142 184 138 200L118 172Z' fill='#5b4a8f' stroke='{line}' {EDGE}/><path d='M64 208Q100 222 136 208' fill='none' stroke='{trim}' stroke-width='3.5'/><circle cx='100' cy='152' r='5' fill='{trim}' stroke='{line}' stroke-width='2'/><path d='M77 180Q100 188 123 180' fill='none' stroke='{trim}' stroke-width='4'/>", skirt(&cloth, "")),
        "blazer" => format!("<path d='M80 184H120L122 214H102L100 200L98 214H78Z' fill='#4a4f5e' stroke='{line}' {EDGE}/>{top}<path d='M88 142L100 172L112 142Q100 150 88 142Z' fill='#fff' stroke='{line}' stroke-width='2'/><path d='M97 150H103L105 168L100 174L95 168Z' fill='{trim}'/><path d='M88 142L84 156L100 178L116 156L112 142' fill='none' stroke='{deep}' stroke-width='4'/><circle cx='100' cy='182' r='2' fill='#f2c14e'/>"),
        _ => format!("{top}{}{}<path d='M100 158L84 150V168Z M100 158L116 150V168Z' fill='{trim}' stroke='{line}' stroke-width='2' stroke-linejoin='round'/><circle cx='100' cy='159' r='4.5' fill='#ffd34d' stroke='{line}' stroke-width='2'/>",
            format_args!("<path d='M80 190L56 214Q100 232 144 214L120 190Z' fill='{trim}' stroke='{line}' {EDGE}/>"), skirt(&cloth, &format!("<path d='M62 209Q100 223 138 209' fill='none' stroke='{trim}' stroke-width='4'/>"))),
    };
    let tail = match w.head {
        "cat" => limb("M112 196C150 214 158 186 150 164", &c(w.hair), 8.),
        "fox" => format!("<path d='M112 198C150 224 178 196 166 154C150 160 136 168 126 184Z' fill='{}' stroke='{line}' {EDGE}/><path d='M166 154C156 158 150 162 146 168Q158 172 168 170Q168 162 166 154Z' fill='#e9a24c'/>", c(w.hair)),
        _ => String::new(),
    };
    // On the head, in the head's own measure
    let hat = match w.outfit {
        _ if w.id == "mochi" => format!("<g stroke='{line}' {EDGE}><path d='M66 22C44-8 14 12 20 66C22 88 38 88 42 70C44 50 52 38 70 34Z M134 22C156-8 186 12 180 66C178 88 162 88 158 70C156 50 148 38 130 34Z' fill='{cloth}'/><path d='M36 112C24 52 54 16 100 16C146 16 176 52 164 112C160 88 152 66 134 54Q100 40 66 54C48 66 40 88 36 112Z' fill='{cloth}'/></g><path d='M52 24C36 20 28 40 30 62C34 60 34 48 38 42C42 34 48 30 56 28Z M148 24C164 20 172 40 170 62C166 60 166 48 162 42C158 34 152 30 144 28Z' fill='#ffc4d2'/><path d='M54 50C62 34 78 26 96 25' fill='none' stroke='#fff' stroke-width='5' stroke-linecap='round' opacity='.6'/>"),
        _ if FAMOUS.iter().any(|f| f.id == w.id) => String::new(),
        "maid" => "<path d='M52 46Q60 26 72 34Q82 16 94 28Q106 14 116 28Q128 18 136 36Q148 32 150 50Q100 26 52 46Z' fill='#fff' stroke='#8a8794' stroke-width='3' stroke-linejoin='round'/>".into(),
        "witch" => format!("<path d='M20 52Q100 14 180 52Q168 66 100 56Q32 66 20 52Z M54 44C70 14 84-14 128-22C122-6 134 14 146 44Q100 28 54 44Z' fill='{cloth}' stroke='{line}' {EDGE}/><path d='M56 41Q100 26 145 41L143 31Q100 17 61 31Z' fill='{trim}'/>"),
        "kimono" => "<g fill='#fff2f6' stroke='#c9567e' stroke-width='2'><circle cx='146' cy='50' r='7'/><circle cx='158' cy='58' r='7'/><circle cx='154' cy='72' r='7'/><circle cx='141' cy='70' r='7'/><circle cx='137' cy='58' r='7'/></g><circle cx='147' cy='61' r='5' fill='#ffd34d'/>".into(),
        "idol" => format!("<path d='M126 34L104 22V46Z M126 34L148 22V46Z' fill='{cloth}' stroke='{line}' {EDGE}/><circle cx='126' cy='34' r='5' fill='#ffd34d'/>"),
        "miko" => "<path d='M44 78L30 84L46 92Z M44 78L58 70L56 86Z' fill='#d0402f' stroke='#7c2436' stroke-width='2' stroke-linejoin='round'/>".into(),
        _ => String::new(),
    };
    let heart = |x: i32, y: i32, k: f32| format!("<path transform='translate({x} {y}) scale({k})' d='M0 6C-14-4-8-14 0-7C8-14 14-4 0 6Z' fill='#ff5c86' stroke='#fff' stroke-width='1.5'/>");
    let extra = match mood {
        Mood::Happy if pose == Pose::Jump => heart(30, 40, 1.5) + &heart(172, 26, 1.8) + &heart(182, 66, 1.1),
        Mood::Wow => "<path d='M172 16L168 44M174 56v1' stroke='#ff5c5c' stroke-width='7' stroke-linecap='round'/>".into(),
        Mood::Pout => "<path d='M158 34q8 2 8-8M178 26q-8 0-6 8M178 46q-8-2-8 8M160 50q8 0 8-6' fill='none' stroke='#ff4d5e' stroke-width='4' stroke-linecap='round'/>".into(),
        _ => String::new(),
    };
    let dy = match pose { Pose::Sit => 26, Pose::Held => -4, _ => 0 };
    // Witch hats need the room above.
    let place = "translate(8 18) scale(.92)";
    // It leans the way it goes, and rocks from foot to foot.
    let turn = match pose { Pose::Walk(o, left) => format!("{} rotate({} 100 255)", if left { "matrix(-1 0 0 1 200 0)" } else { "" }, if o { 4 } else { 0 }), _ => String::new() };
    // A small body under a big head
    let low = "translate(5 57) scale(.95 .78)";
    let ground = if matches!(pose, Pose::Jump | Pose::Held) { "" } else { "<ellipse cx='100' cy='261' rx='42' ry='6' fill='#000' opacity='.2'/>" };
    let (under, over) = if sit { (String::new(), legs) } else { (legs, String::new()) };
    format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 -14 200 284'><g transform='{turn}'>{ground}<g transform='translate(0 {dy})'><g transform='{place}'>{back}</g><g transform='{low}'>{tail}</g></g><g transform='{low}'>{under}<g transform='translate(0 {})'><path d='M93 134V148H107V134Z' fill='#f7c4b6'/>{left}{body}<path d='M80 142Q100 176 120 142Q122 158 112 166H88Q78 158 80 142Z' fill='#1c1024' opacity='.2'/>{right}</g>{over}</g><g transform='translate(0 {dy})'><g transform='{place}'>{front}<g transform='translate(-18 -13) scale(1.18 1.06)'>{hat}</g></g></g><g transform='{low}'>{left_up}{right_up}</g></g>{extra}</svg>", dy as f32 / 0.78)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_can_be_drawn() {
        for (i, w) in BUSTS.iter().chain(&CHIBIS).chain(&FAMOUS).enumerate() {
            for m in [Mood::Open, Mood::Blink, Mood::Happy, Mood::Asleep, Mood::Talk, Mood::Wow, Mood::Pout] {
                let p = crate::gfx::svg(bust(w, m, i % 2 == 0).as_bytes(), 100, 112).unwrap();
                // The face is there, and the corner is clear.
                assert!(p.pixel(50, 68).unwrap().alpha() == 255 && p.pixel(0, 0).unwrap().alpha() == 0, "{} {m:?}", w.id);
                for pose in [Pose::Stand, Pose::Wave(true), Pose::Jump, Pose::Sit, Pose::Held, Pose::Walk(true, true)] {
                    let p = crate::gfx::svg(chibi(w, m, pose, false).as_bytes(), 100, 142).unwrap();
                    assert!(p.pixel(50, 80).unwrap().alpha() == 255 && p.pixel(0, 0).unwrap().alpha() == 0, "{} {m:?} {pose:?}", w.id);
                }
            }
        }
    }
}
