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
pub const CHIBIS: [Who; 8] = [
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
}
const EDGE: &str = "stroke-width='3' stroke-linejoin='round'";
const DARK: &str = "#2a2030";

/// What is behind the body, and what is before it: hair and ears, then face and fringe
fn head(w: &Who, mood: Mood, music: bool) -> (String, String) {
    let h = |c: Col| format!("#{:06x}", c.to_hex());
    let (hair, eye) = (Col::hex(w.hair), Col::hex(w.eyes));
    let (dark, light, line) = (h(hair.mix(Col::BLACK, 0.2)), h(hair.mix(Col::WHITE, 0.4)), h(hair.mix(Col::BLACK, 0.62)));
    let (hair, cloth) = (h(hair), h(Col::hex(if w.outfit.is_empty() { w.cloth } else { w.trim })));
    let back = match w.head {
        "tails" => format!("<path d='M44 66C8 60-4 112 12 176C16 190 24 196 28 188C36 164 36 128 54 100Z M156 66C192 60 204 112 188 176C184 190 176 196 172 188C164 164 164 128 146 100Z'/><circle cx='40' cy='72' r='9' fill='{cloth}'/><circle cx='160' cy='72' r='9' fill='{cloth}'/>"),
        "pony" => format!("<path d='M150 40C196 30 206 96 184 150C180 164 170 166 168 156C172 120 166 90 140 70Z'/><path d='M38 96C32 126 36 150 50 160L150 160C164 150 168 126 162 96Z'/><circle cx='150' cy='46' r='10' fill='{cloth}'/>"),
        "hime" => "<path d='M34 90C24 140 24 190 30 226L64 230L136 230L170 226C176 190 176 140 166 90Z'/>".into(),
        "long" | "fox" => "<path d='M34 96C26 140 22 176 34 206C60 214 140 214 166 206C178 176 174 140 166 96Z'/>".into(),
        "bun" => "<circle cx='52' cy='36' r='22'/><circle cx='148' cy='36' r='22'/><path d='M38 96C34 124 36 146 46 158L154 158C164 146 166 124 162 96Z'/>".into(),
        // Spikes take the colour of the fringe, or they would look like a shadow.
        "spiky" => format!("<path fill='{hair}' d='M30 120L14 96L34 88L14 58L42 60L38 26L68 38L80 4L100 28L124 2L134 36L164 24L160 60L188 56L168 88L188 98L168 120Q100 150 30 120Z'/>"),
        "duck" => format!("<path fill='{hair}' d='M40 122L18 112L36 98L8 84L36 74L14 46L46 54L48 22L74 38L100 12L126 36L152 20L152 54L186 44L166 76L194 86L166 98L182 114L160 124Z'/>"),
        "goku" => format!("<path fill='{hair}' d='M44 108L4 96L36 78L0 46L42 48L30 6L72 30L84-14L110 22L144-12L140 30L184 8L162 50L200 56L166 78L194 102L156 108Z'/>"),
        "silver" => format!("<path fill='{hair}' d='M38 106L22 82L40 72L32 40L60 46L72 8L92 32L124-8L128 28L170 0L156 38L194 32L166 64L186 86L162 106Z'/>"),
        "gojo" => format!("<path fill='{hair}' d='M42 102L26 72L44 66L34 28L64 40L70 2L94 28L108-6L124 28L150 4L146 40L174 30L158 68L174 78L158 102Z'/>"),
        "crop" => format!("<path fill='{hair}' d='M40 112L28 90L38 78L32 56L48 52L52 30L72 34L84 16L102 26L120 14L132 32L150 30L152 52L168 58L162 78L172 92L160 112Z'/>"),
        "miku" => "<path d='M44 58C-6 56-10 150 2 240C22 244 34 204 38 164C42 130 48 112 56 96Z M156 58C206 56 210 150 198 240C178 244 166 204 162 164C158 130 152 112 144 96Z'/><g fill='#2b2f36' stroke='#e0457b' stroke-width='4'><rect x='30' y='54' width='18' height='26' rx='4'/><rect x='152' y='54' width='18' height='26' rx='4'/></g>".into(),
        _ => "<path d='M38 96C32 126 36 150 50 160L150 160C164 150 168 126 162 96Z'/>".into(),
    };
    let ears = match w.head {
        "cat" | "fox" => {
            let y = if w.head == "fox" { 0 } else { 10 };
            format!("<path d='M42 74L38 {y}L86 36Z M158 74L162 {y}L114 36Z' fill='{hair}' stroke='{line}' {EDGE}/><path d='M50 58L47 {}L72 40Z M150 58L153 {}L128 40Z' fill='#ffc3cf'/>", y + 19, y + 19)
        }
        _ => String::new(),
    };
    let arc = |x: i32, d: &str| format!("<path d='{d}' transform='translate({x} 0)' fill='none' stroke='{DARK}' stroke-width='4.5' stroke-linecap='round'/>");
    let eye = |x: i32| match mood {
        Mood::Open | Mood::Talk | Mood::Pout => {
            // An angry brow for the pout
            let brow = if mood == Mood::Pout { arc(x, if x < 100 { "M-13 94L9 101" } else { "M13 94L-9 101" }) } else { String::new() };
            format!("<ellipse cx='{x}' cy='124' rx='13' ry='17' fill='#fff'/><ellipse cx='{x}' cy='125' rx='11.5' ry='15.5' fill='{}'/><ellipse cx='{x}' cy='131' rx='9' ry='9' fill='{}'/><ellipse cx='{x}' cy='123' rx='5' ry='7.5' fill='#1d1826'/><circle cx='{}' cy='117' r='4.6' fill='#fff'/><circle cx='{}' cy='132' r='2.4' fill='#fff'/>{}{brow}", h(eye.mix(Col::BLACK, 0.3)), h(eye.mix(Col::WHITE, 0.25)), x - 4, x + 4, arc(x, "M-14 117Q0 98 14 117"))
        }
        Mood::Wow => format!("<circle cx='{x}' cy='124' r='15' fill='#fff' stroke='{DARK}' stroke-width='3.5'/><circle cx='{x}' cy='124' r='5.5' fill='{}'/>", h(eye.mix(Col::BLACK, 0.4))),
        Mood::Happy => arc(x, "M-12 130Q0 108 12 130"),
        _ => arc(x, "M-12 122Q0 136 12 122"),
    };
    let mouth = match mood {
        Mood::Happy | Mood::Talk => "<path d='M90 146Q100 166 110 146Z' fill='#d8455c' stroke='#7c2436' stroke-width='2.5' stroke-linejoin='round'/>",
        Mood::Asleep => "<ellipse cx='100' cy='151' rx='4' ry='3' fill='#b3485a'/>",
        Mood::Wow => "<ellipse cx='100' cy='153' rx='6' ry='8' fill='#b3485a' stroke='#7c2436' stroke-width='2.5'/>",
        Mood::Pout => "<path d='M91 153Q100 144 109 153' fill='none' stroke='#8a3a48' stroke-width='3.5' stroke-linecap='round'/>",
        _ => "<path d='M92 148Q96 153 100 148Q104 153 108 148' fill='none' stroke='#8a3a48' stroke-width='3' stroke-linecap='round'/>",
    };
    let fringe = match w.head {
        "spiky" | "crop" => "M40 106C34 60 60 32 100 32C140 32 166 60 160 106L151 78L140 92L128 68L114 88L100 64L86 88L72 68L60 92L49 78Z",
        "goku" => "M40 106C34 56 64 34 100 34C136 34 166 56 160 106L148 74L138 84L124 62L112 100L92 64L82 86L64 66L52 84Z",
        "duck" => "M38 136C26 60 60 26 100 26C140 26 174 60 162 136L149 110L146 78L122 54L104 90L86 54L58 76L51 110Z",
        "silver" | "gojo" => "M42 102C36 56 62 34 100 34C138 34 164 56 158 102L148 72L130 66L112 78L96 62L76 78L58 68Z",
        _ => "M38 124C24 36 68 20 100 20C132 20 176 36 162 124C158 112 154 98 149 88C146 98 138 104 128 107C131 97 129 86 125 78C116 93 98 104 78 107C86 97 89 88 89 80C78 94 62 100 52 102C46 108 42 114 38 124Z",
    };
    let (mask, marks) = marks(w.id);
    let phones = if music { "<path d='M36 104C30 6 170 6 164 104' fill='none' stroke='#2b2b34' stroke-width='9'/><rect x='24' y='92' width='22' height='42' rx='10' fill='#ff5c8a' stroke='#2b2b34' stroke-width='3'/><rect x='154' y='92' width='22' height='42' rx='10' fill='#ff5c8a' stroke='#2b2b34' stroke-width='3'/>" } else { "" };
    let sleep = if mood == Mood::Asleep { "<path d='M160 40h16l-16 18h16M182 14h12l-12 14h12' fill='none' stroke='#8fa8ff' stroke-width='4.5' stroke-linecap='round' stroke-linejoin='round'/>" } else { "" };
    let blush = if matches!(mood, Mood::Happy | Mood::Pout) { ".8" } else { ".55" };
    (format!("<g fill='{dark}' stroke='{line}' stroke-width='3'>{back}</g>{ears}"),
    format!("<path d='M46 98C44 146 72 170 100 172C128 170 156 146 154 98C150 50 50 50 46 98Z' fill='#ffe6d8' stroke='{line}' stroke-width='3'/>\
<ellipse cx='62' cy='144' rx='10' ry='5.5' fill='#ff8fa3' opacity='{blush}'/><ellipse cx='138' cy='144' rx='10' ry='5.5' fill='#ff8fa3' opacity='{blush}'/>{}{}{mouth}{mask}\
<path d='{fringe}' fill='{hair}' stroke='{line}' {EDGE}/>\
<path d='M62 50Q82 34 108 36' fill='none' stroke='{light}' stroke-width='7' stroke-linecap='round' opacity='.8'/>{marks}{phones}{sleep}", eye(74), if w.id == "zoro" { arc(126, "M-12 124Q0 134 12 124") } else { eye(126) }))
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
    format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 200 224'>{back}\
<path d='M54 224C54 186 74 172 100 172C126 172 146 186 146 224Z' fill='#{cloth:06x}' stroke='{line}' stroke-width='3'/><path d='M80 176L100 200L120 176L112 170H88Z' fill='#{cloth_dark:06x}'/><path d='M88 164V174Q100 186 112 174V164Z' fill='#f6cdb8'/>\
{front}</svg>")
}
/// 200 by 284, standing on the lower edge
pub fn chibi(w: &Who, mood: Mood, pose: Pose, music: bool) -> String {
    let c = |h: u32| format!("#{h:06x}");
    let shade = |h: u32, k: f32| c(Col::hex(h).mix(Col::BLACK, k).to_hex());
    let (cloth, trim, line, skin) = (c(w.cloth), c(w.trim), shade(w.hair, 0.66), "#ffe0d0".to_string());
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
        _ => leg("M90 204V246") + &leg("M110 204V246") + &foot(87., 253., 12., 7.5) + &foot(113., 253., 12., 7.5),
    };
    // The arm with a hand at its end; wide sleeves hang from it
    let arm = |x: f32, y: f32, cx: f32, cy: f32, hx: f32, hy: f32| {
        let hand = format!("<circle cx='{hx}' cy='{hy}' r='6.5' fill='{skin}' stroke='{line}' stroke-width='2.5'/>");
        let wide = if robe { format!("<path d='M{x} {}L{hx} {}L{} {}Q{cx} {} {x} {}Z' fill='{sleeve}' stroke='{line}' {EDGE}/>", y - 6., hy - 6., hx + (hx - 100.).signum() * 2., hy + 20., cy + 26., y + 12.) } else { String::new() };
        hand + &wide + &limb(&format!("M{x} {y}Q{cx} {cy} {} {}", hx + (x - hx) * 0.18, hy + (y - hy) * 0.18), &sleeve, 10.)
    };
    let left = match pose { Pose::Jump => arm(85., 152., 62., 146., 48., 126.), Pose::Held => arm(85., 152., 66., 160., 58., 184.), Pose::Sit => arm(85., 152., 72., 172., 86., 188.), _ => arm(85., 152., 70., 166., 66., 186.) };
    let right = match pose {
        Pose::Wave(o) => if o { arm(115., 152., 140., 152., 150., 124.) } else { arm(115., 152., 142., 154., 160., 134.) },
        Pose::Jump => arm(115., 152., 138., 146., 152., 126.), Pose::Held => arm(115., 152., 134., 160., 142., 184.), Pose::Sit => arm(115., 152., 128., 172., 114., 188.), _ => arm(115., 152., 130., 166., 134., 186.),
    };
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
    let dy = match pose { Pose::Sit => 38, Pose::Held => -4, _ => 0 };
    // Witch hats need the room above.
    let place = "translate(20 6) scale(.8)";
    let ground = if matches!(pose, Pose::Jump | Pose::Held) { "" } else { "<ellipse cx='100' cy='261' rx='42' ry='6' fill='#000' opacity='.2'/>" };
    let (under, over) = if sit { (String::new(), legs) } else { (legs, String::new()) };
    format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 -14 200 284'>{ground}<g transform='translate(0 {dy})'><g transform='{place}'>{back}</g>{tail}</g>{under}<g transform='translate(0 {dy})'><path d='M93 134V148H107V134Z' fill='#f6cdb8'/>{left}{body}{right}<g transform='{place}'>{front}{hat}</g></g>{over}{extra}</svg>")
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
                for pose in [Pose::Stand, Pose::Wave(true), Pose::Jump, Pose::Sit, Pose::Held] {
                    let p = crate::gfx::svg(chibi(w, m, pose, false).as_bytes(), 100, 142).unwrap();
                    assert!(p.pixel(50, 80).unwrap().alpha() == 255 && p.pixel(0, 0).unwrap().alpha() == 0, "{} {m:?} {pose:?}", w.id);
                }
            }
        }
    }
}
