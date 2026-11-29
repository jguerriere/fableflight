//! The stroke font the instruments, placards and radios are lettered in, and
//! the little preprocessor that lets plane.wgsl write its lettering as text.
//!
//! Each glyph is a few polylines in a box 1 wide and 2 tall (baseline at 0),
//! set 1.45 apart. The shader gets them as packed segments (see `// @FONT`
//! there). Strings are written `S("ALT 29.92")` in the shader and become a
//! `Str` literal: six bits a glyph, five glyphs to each of four words (up to
//! twenty), and the length; `G('.')` is one glyph's index.
//!
//! The cockpit's printed legends (placards, key tops, panel lettering) are
//! every all-capitals string literal in cabin.rs, gathered here so the shader
//! gets them as a table (`LEGA`, `LEGB`: a legend's first and second line,
//! split at `|`) and cabin.rs can refer to one by its text.

/// Every character the font has, in glyph order (digits first, so a digit's
/// glyph is its value). `@` is the GPS's direct-to key (a D with an arrow
/// through it), `<` and `>` are pointers, `#` a filled block.
pub const CHARS: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ ./-:°↑↓↔+,×<>@#()'%";

/// Strokes, one entry per character of `CHARS`: polylines split by `;`,
/// points by spaces, x,y in the glyph box.
const STROKES: [&str; 56] = [
    "0.25,0 0.75,0 1,0.4 1,1.6 0.75,2 0.25,2 0,1.6 0,0.4 0.25,0",
    "0.5,0 0.5,2 0.2,1.65; 0.2,0 0.8,0",
    "0,1.6 0.25,2 0.75,2 1,1.6 1,1.25 0,0 1,0",
    "0,1.7 0.25,2 0.75,2 1,1.65 1,1.35 0.7,1.05 0.35,1.05; 0.7,1.05 1,0.75 1,0.35 0.75,0 0.25,0 0,0.3",
    "0.75,0 0.75,2 0,0.6 1,0.6",
    "1,2 0.05,2 0,1.1 0.65,1.2 1,0.85 1,0.35 0.7,0 0.25,0 0,0.3",
    "0.9,1.9 0.6,2 0.3,2 0,1.5 0,0.4 0.3,0 0.7,0 1,0.35 1,0.8 0.7,1.15 0.3,1.15 0,0.85",
    "0,2 1,2 0.35,0",
    "0.5,1.1 0.15,1.3 0.1,1.75 0.35,2 0.65,2 0.9,1.75 0.85,1.3 0.5,1.1 0.05,0.85 0,0.35 0.3,0 0.7,0 1,0.35 0.95,0.85 0.5,1.1",
    "0.1,0.1 0.4,0 0.7,0 1,0.5 1,1.6 0.7,2 0.3,2 0,1.65 0,1.2 0.3,0.85 0.7,0.85 1,1.15",
    // A-Z
    "0,0 0.5,2 1,0; 0.2,0.75 0.8,0.75",
    "0,0 0,2 0.7,2 0.95,1.8 0.95,1.3 0.7,1.05 0,1.05; 0.7,1.05 1,0.8 1,0.25 0.75,0 0,0",
    "1,1.65 0.75,2 0.25,2 0,1.6 0,0.4 0.25,0 0.75,0 1,0.35",
    "0,0 0,2 0.6,2 1,1.55 1,0.45 0.6,0 0,0",
    "1,0 0,0 0,2 1,2; 0,1.05 0.75,1.05",
    "0,0 0,2 1,2; 0,1.05 0.7,1.05",
    "1,1.65 0.75,2 0.25,2 0,1.6 0,0.4 0.25,0 0.75,0 1,0.35 1,0.9 0.55,0.9",
    "0,0 0,2; 1,0 1,2; 0,1.05 1,1.05",
    "0.5,0 0.5,2; 0.2,0 0.8,0; 0.2,2 0.8,2",
    "1,2 1,0.35 0.75,0 0.25,0 0,0.35",
    "0,0 0,2; 1,2 0,0.75; 0.35,1.1 1,0",
    "0,2 0,0 1,0",
    "0,0 0,2 0.5,1 1,2 1,0",
    "0,0 0,2 1,0 1,2",
    "0.3,0 0.7,0 1,0.45 1,1.55 0.7,2 0.3,2 0,1.55 0,0.45 0.3,0",
    "0,0 0,2 0.75,2 1,1.75 1,1.2 0.75,0.95 0,0.95",
    "0.3,0 0.7,0 1,0.45 1,1.55 0.7,2 0.3,2 0,1.55 0,0.45 0.3,0; 0.6,0.45 1.05,-0.1",
    "0,0 0,2 0.75,2 1,1.75 1,1.2 0.75,0.95 0,0.95; 0.45,0.95 1,0",
    "1,1.7 0.75,2 0.25,2 0,1.7 0,1.35 0.25,1.05 0.75,0.95 1,0.65 1,0.3 0.75,0 0.25,0 0,0.3",
    "0,2 1,2; 0.5,2 0.5,0",
    "0,2 0,0.4 0.3,0 0.7,0 1,0.4 1,2",
    "0,2 0.5,0 1,2",
    "0,2 0.25,0 0.5,1.2 0.75,0 1,2",
    "0,0 1,2; 0,2 1,0",
    "0,2 0.5,1.05 1,2; 0.5,1.05 0.5,0",
    "0,2 1,2 0,0 1,0",
    // space . / - : °
    "",
    "0.47,0.06 0.53,0.06",
    "0.1,0 0.9,2",
    "0.2,1 0.8,1",
    "0.47,0.45 0.53,0.45; 0.47,1.4 0.53,1.4",
    "0.3,1.75 0.5,1.95 0.7,1.75 0.5,1.55 0.3,1.75",
    // arrows: up, down, both ways
    "0.5,0 0.5,2; 0.15,1.5 0.5,2 0.85,1.5",
    "0.5,2 0.5,0; 0.15,0.5 0.5,0 0.85,0.5",
    "0,1 1,1; 0.3,1.35 0,1 0.3,0.65; 0.7,1.35 1,1 0.7,0.65",
    // + , ×
    "0.15,1 0.85,1; 0.5,0.65 0.5,1.35",
    "0.55,0.12 0.35,-0.3",
    "0.2,0.6 0.8,1.4; 0.2,1.4 0.8,0.6",
    // < > (pointers), direct-to
    "0.9,1.7 0.1,1 0.9,0.3",
    "0.1,1.7 0.9,1 0.1,0.3",
    "0.15,0.25 0.15,1.75 0.55,1.75 0.85,1.4 0.85,0.6 0.55,0.25 0.15,0.25; -0.25,1 1.25,1; 0.95,1.3 1.25,1 0.95,0.7",
    // a filled block (strokes close enough to fill it)
    "0.1,0.1 0.9,0.1; 0.1,0.5 0.9,0.5; 0.1,0.9 0.9,0.9; 0.1,1.3 0.9,1.3; 0.1,1.7 0.9,1.7; 0.1,1.9 0.9,1.9",
    // ( ) ' %
    "0.7,2.1 0.4,1.5 0.4,0.5 0.7,-0.1",
    "0.3,2.1 0.6,1.5 0.6,0.5 0.3,-0.1",
    "0.5,2 0.45,1.55",
    "0.1,0 0.9,2; 0.2,1.7 0.3,1.7; 0.7,0.3 0.8,0.3",
];

/// The legends: every string literal in cabin.rs written in the font's own
/// characters (capitals, figures, signs), and the figures on their own.
pub fn legends() -> &'static [String] {
    static L: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    L.get_or_init(|| {
        let src = include_str!("cabin.rs");
        let mut out: Vec<String> = (0..10).map(|d| d.to_string()).collect();
        for (k, lit) in src.split('"').enumerate() {
            let ok = k % 2 == 1 && !lit.is_empty() && lit.chars().all(|c| c == '|' || CHARS.contains(c)) && lit.chars().any(|c| c != ' ' && c != '|');
            if ok && !out.iter().any(|o| o == lit) {
                out.push(lit.to_string());
            }
        }
        out
    })
}
/// A legend's number in the table.
pub fn legend_id(text: &str) -> u32 {
    legends().iter().position(|l| l == text).unwrap_or_else(|| panic!("legend {text:?} is not a string literal in cabin.rs")) as u32
}

/// Glyph index of a character (panics on one the font lacks: a typo in the shader).
pub fn index(c: char) -> u32 {
    CHARS.chars().position(|x| x == c).unwrap_or_else(|| panic!("no glyph for {c:?}")) as u32
}

/// The segments of every glyph as (x0, y0, x1, y1), and where each glyph's start.
pub fn segments() -> (Vec<[f32; 4]>, Vec<u32>) {
    let mut segs = Vec::new();
    let mut start = Vec::new();
    for s in STROKES {
        start.push(segs.len() as u32);
        for line in s.split(';') {
            let pts: Vec<[f32; 2]> = line
                .split_whitespace()
                .map(|p| {
                    let mut it = p.split(',').map(|v| v.trim().parse::<f32>().unwrap());
                    [it.next().unwrap(), it.next().unwrap()]
                })
                .collect();
            for w in pts.windows(2) {
                segs.push([w[0][0], w[0][1], w[1][0], w[1][1]]);
            }
        }
    }
    start.push(segs.len() as u32);
    (segs, start)
}

/// One segment packed in a word: a byte each for x0, y0, x1, y1 (see `seg_of` in plane.wgsl).
fn pack_seg(s: [f32; 4]) -> u32 {
    let qx = |x: f32| ((x + 0.5) * 100.0).round().clamp(0.0, 255.0) as u32;
    let qy = |y: f32| ((y + 0.5) * 80.0).round().clamp(0.0, 255.0) as u32;
    qx(s[0]) | qy(s[1]) << 8 | qx(s[2]) << 16 | qy(s[3]) << 24
}

/// The `Str` literal for a piece of text.
pub fn str_lit(t: &str) -> String {
    let g: Vec<u32> = t.chars().map(index).collect();
    assert!(g.len() <= 20, "string too long for a Str: {t:?}");
    let mut w = [0u32; 4];
    for (k, x) in g.iter().enumerate() {
        w[k / 5] |= x << (6 * (k % 5));
    }
    format!("Str(vec4u({}u, {}u, {}u, {}u), {}u)", w[0], w[1], w[2], w[3], g.len())
}

/// The shader with its font put in and its `S("...")` / `G('.')` written out.
pub fn expand(src: &str) -> String {
    let (segs, start) = segments();
    let font = format!(
        "const GSEG = array<u32, {}>({});\nconst GSTART = array<u32, {}>({});\n",
        segs.len(),
        segs.iter().map(|s| format!("{}u", pack_seg(*s))).collect::<Vec<_>>().join(", "),
        start.len(),
        start.iter().map(|s| format!("{s}u")).collect::<Vec<_>>().join(", ")
    );
    let (mut la, mut lb) = (Vec::new(), Vec::new());
    for l in legends() {
        let mut it = l.splitn(2, '|');
        la.push(str_lit(it.next().unwrap_or("")));
        lb.push(str_lit(it.next().unwrap_or("")));
    }
    let font = format!(
        "struct Str {{ c: vec4u, n: u32 }};\n{font}const LEGA = array<Str, {n}>({});\nconst LEGB = array<Str, {n}>({});\n",
        la.join(", "),
        lb.join(", "),
        n = la.len()
    );
    let src = src.replace("// @FONT", &font);
    let mut out = String::with_capacity(src.len() + 4096);
    let mut rest = src.as_str();
    loop {
        let s = rest.find("S(\"");
        let g = rest.find("G('");
        let (at, is_str) = match (s, g) {
            (Some(a), Some(b)) => if a < b { (a, true) } else { (b, false) },
            (Some(a), None) => (a, true),
            (None, Some(b)) => (b, false),
            (None, None) => break,
        };
        // Only where the S or G starts a word (not the tail of some other name).
        let prev = rest[..at].chars().last();
        if prev.is_some_and(|c| c.is_alphanumeric() || c == '_') {
            out.push_str(&rest[..at + 3]);
            rest = &rest[at + 3..];
            continue;
        }
        out.push_str(&rest[..at]);
        let body = &rest[at + 3..];
        if is_str {
            let end = body.find("\")").expect("unterminated S(\"");
            out.push_str(&str_lit(&body[..end]));
            rest = &body[end + 2..];
        } else {
            let c = body.chars().next().unwrap();
            let after = &body[c.len_utf8()..];
            assert!(after.starts_with("')"), "bad G('.')");
            out.push_str(&format!("{}u", index(c)));
            rest = &after[2..];
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_char_has_strokes() {
        assert_eq!(CHARS.chars().count(), STROKES.len());
        assert!(STROKES.len() <= 64);
        let (segs, start) = segments();
        assert_eq!(start.len(), STROKES.len() + 1);
        // The shader looks at one glyph's strokes per pixel: keep each short.
        for w in start.windows(2) {
            assert!(w[1] - w[0] <= 16);
        }
        for s in segs {
            assert!(s.iter().all(|v| (-0.5..2.6).contains(v)));
        }
        assert_eq!(index('7'), 7);
        assert!(str_lit("KNOTS").ends_with("5u)"));
        // Every legend fits a Str a line.
        for l in legends() {
            for line in l.split('|') {
                assert!(line.chars().count() <= 20, "{l}");
            }
        }
        assert!(legend_id("MASTER") > 9);
    }
}
