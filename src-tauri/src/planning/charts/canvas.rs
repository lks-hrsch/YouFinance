//! Drawing: an SVG that grows from top to bottom and becomes a PNG.
//!
//! The font is part of the program, so that charts look the same everywhere and also work on a server without any fonts.
//! Sizes are chosen for a phone, where the 800 units of the width shrink to about half.

use resvg::{
    tiny_skia::{
        Color,
        Pixmap,
        Transform,
    },
    usvg::{
        Font,
        FontData,
        FontKey,
        FontResolver,
        Options,
        Resolvers,
        Tree,
    },
};

use super::super::store::{
    self,
    Result,
};

pub const WIDTH: f64 = 800.0;
pub const MARGIN: f64 = 32.0;
pub const RIGHT: f64 = WIDTH - MARGIN;
/// Pixels per unit
const SCALE: f32 = 2.0;

pub const BLUE: &str = "#257de0";
pub const LIGHT_BLUE: &str = "#cce3fd";
pub const ORANGE: &str = "#f47230";
pub const AQUA: &str = "#00b894";
pub const RED: &str = "#dc3c3d";
/// What is not the point of the chart: totals, the rest, unknown parts
pub const GREY: &str = "#a3a3a3";
pub const GRID: &str = "#e7e7e7";
pub const AXIS: &str = "#c2c2c2";
const INK: &str = "#191919";
const SOFT_INK: &str = "#666666";

#[derive(Clone, Copy)]
pub struct Style {
    size: f64,
    weight: u16,
    ink: &'static str,
}

const TITLE: Style = Style { size: 32.0, weight: 600, ink: INK };
const MESSAGE: Style = Style { size: 22.0, weight: 400, ink: SOFT_INK };
pub const LABEL: Style = Style { size: 22.0, weight: 400, ink: INK };
pub const VALUE: Style = Style { size: 22.0, weight: 600, ink: INK };
pub const NOTE: Style = Style { size: 19.0, weight: 400, ink: SOFT_INK };
pub const HERO: Style = Style { size: 76.0, weight: 600, ink: INK };

#[derive(Clone, Copy)]
pub enum Anchor {
    Start,
    Middle,
    End,
}

pub struct Canvas {
    body: String,
    /// Where the next thing goes
    pub y: f64,
}

impl Canvas {
    pub fn new(title: &str, message: &str) -> Self {
        let mut canvas = Canvas { body: String::new(), y: MARGIN };
        canvas.paragraph(title, TITLE);
        canvas.y += 4.0;
        canvas.paragraph(message, MESSAGE);
        canvas.y += 28.0;
        canvas
    }

    /// Text over the whole width, in as many lines as it needs.
    pub fn paragraph(&mut self, text: &str, style: Style) {
        for line in wrap(text, style, RIGHT - MARGIN) {
            self.y += style.size * 1.3;
            self.text(MARGIN, self.y - style.size * 0.3, &line, style, Anchor::Start);
        }
    }

    /// Text on a baseline.
    pub fn text(&mut self, x: f64, y: f64, text: &str, style: Style, anchor: Anchor) {
        self.body += &text_element(x, y, text, style, anchor, "");
    }

    /// Text that stays readable on top of lines.
    pub fn text_over_lines(&mut self, x: f64, y: f64, text: &str, style: Style, anchor: Anchor) {
        let halo = r##" stroke="#ffffff" stroke-width="6" stroke-linejoin="round" paint-order="stroke""##;
        self.body += &text_element(x, y, text, style, anchor, halo);
    }

    pub fn rect(&mut self, x: f64, y: f64, width: f64, height: f64, radius: f64, color: &str) {
        self.body += &format!(
            r#"<rect x="{x:.1}" y="{y:.1}" width="{width:.1}" height="{height:.1}" rx="{radius}" fill="{color}"/>"#
        );
    }

    /// A bar that is square where it starts and round where it ends, to the right or upwards.
    pub fn bar(&mut self, x: f64, y: f64, width: f64, height: f64, upwards: bool, color: &str) {
        let (right, bottom) = (x + width, y + height);
        let r = 4f64.min(if upwards { height } else { width });
        let path = if upwards {
            format!("M{x:.1} {bottom:.1}V{:.1}q0 -{r} {r} -{r}H{:.1}q{r} 0 {r} {r}V{bottom:.1}z", y + r, right - r)
        } else {
            format!("M{x:.1} {y:.1}H{:.1}q{r} 0 {r} {r}V{:.1}q0 {r} -{r} {r}H{x:.1}z", right - r, bottom - r)
        };
        self.body += &format!(r#"<path d="{path}" fill="{color}"/>"#);
    }

    pub fn line(&mut self, from: (f64, f64), to: (f64, f64), width: f64, color: &str) {
        self.polyline(&[from, to], width, color, "");
    }

    /// A limit or target, not a figure of its own.
    pub fn reference_line(&mut self, from: (f64, f64), to: (f64, f64)) {
        self.polyline(&[from, to], 1.5, SOFT_INK, r#" stroke-dasharray="6 4""#);
    }

    pub fn curve(&mut self, points: &[(f64, f64)], color: &str) {
        self.polyline(points, 3.0, color, r#" stroke-linejoin="round" stroke-linecap="round""#);
    }

    fn polyline(&mut self, points: &[(f64, f64)], width: f64, color: &str, more: &str) {
        let points: Vec<_> = points.iter().map(|(x, y)| format!("{x:.1},{y:.1}")).collect();
        self.body += &format!(
            r#"<polyline points="{}" fill="none" stroke="{color}" stroke-width="{width}"{more}/>"#,
            points.join(" ")
        );
    }

    pub fn dot(&mut self, (x, y): (f64, f64), color: &str) {
        self.body += &format!(
            r##"<circle cx="{x:.1}" cy="{y:.1}" r="7" fill="{color}" stroke="#ffffff" stroke-width="3"/>"##
        );
    }

    pub fn png(&self) -> Result<Vec<u8>> {
        let height = self.y + MARGIN;
        let tree = parse(&format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{height:.0}">{}</svg>"#,
            self.body
        ))?;
        let size = tree.size().to_int_size().scale_by(SCALE).ok_or("the chart is too large")?;
        let mut pixmap = Pixmap::new(size.width(), size.height()).ok_or("the chart is too large")?;
        pixmap.fill(Color::WHITE);
        resvg::render(&tree, Transform::from_scale(SCALE, SCALE), &mut pixmap.as_mut());
        pixmap.encode_png().map_err(store::text)
    }
}

fn text_element(x: f64, y: f64, text: &str, style: Style, anchor: Anchor, more: &str) -> String {
    let anchor = match anchor {
        Anchor::Start => "start",
        Anchor::Middle => "middle",
        Anchor::End => "end",
    };
    let Style { size, weight, ink } = style;
    format!(
        r#"<text x="{x:.1}" y="{y:.1}" font-size="{size}" font-weight="{weight}" fill="{ink}" text-anchor="{anchor}"{more}>{}</text>"#,
        escape(text)
    )
}

/// XML has no way to write control characters, so they become spaces.
fn escape(text: &str) -> String {
    text.chars()
        .map(|char| match char {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            char if char.is_control() || matches!(char, '\u{fffe}' | '\u{ffff}') => " ".to_string(),
            char => char.to_string(),
        })
        .collect()
}

// --- text --------------------------------------------------------------------------------------------------------------

pub fn width(text: &str, style: Style) -> f64 {
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1">{}</svg>"#,
        text_element(0.0, 0.0, text, style, Anchor::Start, "")
    );
    let size = parse(&svg).ok().and_then(|tree| tree.root().bounding_box());
    size.map_or(0.0, |size| f64::from(size.width()))
}

/// Shorten a text that is too long, with an ellipsis.
pub fn fit(text: &str, style: Style, room: f64) -> String {
    let full = width(text, style);
    if full <= room {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut keep = (chars.len() as f64 * (room / full).max(0.0)) as usize;
    loop {
        let short = chars[..keep].iter().collect::<String>().trim_end().to_string() + "…";
        if keep == 0 || width(&short, style) <= room {
            return short;
        }
        keep -= 1;
    }
}

fn wrap(text: &str, style: Style, room: f64) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    // an amount and its unit stay together
    for word in text.replace(" €", "\u{a0}€").replace(" %", "\u{a0}%").split(' ') {
        match lines.last_mut() {
            Some(line) if width(&format!("{line} {word}"), style) <= room => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(fit(word, style, room)),
        }
    }
    lines
}

// --- font --------------------------------------------------------------------------------------------------------------

/// Geist, under the SIL Open Font License, see fonts/Geist-OFL.txt. One file with all weights.
static FONT: &[u8] = include_bytes!("../../../fonts/Geist-Variable.ttf");

struct BundledFont;

impl FontResolver for BundledFont {
    fn select_font(&self, _: &Font) -> Option<FontKey> {
        Some(FontKey(0))
    }

    /// There is no other font. Letters it does not have become empty boxes.
    fn select_fallback(&self, _: char, _: &Font, _: &[FontKey]) -> Option<FontKey> {
        None
    }

    fn load(&self, _: FontKey) -> Option<FontData> {
        Some(FontData::new(FONT, 0))
    }
}

fn parse(svg: &str) -> Result<Tree> {
    let resolvers = Resolvers { font: &BundledFont, ..Resolvers::default() };
    Tree::from_str(svg, &Options::default(), &resolvers).map_err(store::text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bold_and_large_text_is_wider() {
        let narrow = width("Housing", LABEL);
        assert!(narrow > 50.0 && narrow < 110.0, "{narrow}");
        assert!(width("Housing", VALUE) > narrow);
        assert!(width("Housing", HERO) > 3.0 * narrow);
        assert_eq!(width("", LABEL), 0.0);
    }

    #[test]
    fn long_text_is_shortened_to_the_room_there_is() {
        assert_eq!(fit("Housing", LABEL, 200.0), "Housing");
        let short = fit("Überlandwerk & Söhne <Holding> Aktiengesellschaft", LABEL, 200.0);
        assert!(short.starts_with("Überlandwerk") && short.ends_with('…'), "{short}");
        assert!(width(&short, LABEL) <= 200.0);
        assert_eq!(fit("Housing", LABEL, 0.0), "…");
    }

    #[test]
    fn amounts_are_not_torn_apart_at_the_end_of_a_line() {
        let text = "one two three four 1,234.56 € and 12 % of five";
        for room in [120, 150, 200, 300] {
            let lines = wrap(text, LABEL, f64::from(room));
            assert!(lines.iter().all(|line| !line.starts_with(['€', '%'])), "{lines:?}");
            assert_eq!(lines.join(" ").replace('\u{a0}', " "), text);
        }
    }

    #[test]
    fn any_name_can_be_drawn() {
        let mut canvas = Canvas::new("<script>&amp;\u{0}\u{b}\u{ffff}\"'", "]]> 株式会社 🐈");
        canvas.text(0.0, 0.0, "</text><image href=\"file:///etc/passwd\"/>", LABEL, Anchor::Middle);
        assert!(canvas.png().unwrap().starts_with(b"\x89PNG"));
    }
}
