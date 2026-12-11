//! Colours as the design writes them: 8-bit channels plus a 0..1 alpha.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: f32,
}

/// A colour as a picker holds it: hue in degrees, saturation and value from 0 to 1.
/// Kept beside the colour it makes, because black has no hue and grey no saturation:
/// taken back from the colour, the picker's marks would jump.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hsv {
    pub h: f32,
    pub s: f32,
    pub v: f32,
}

impl Hsv {
    pub fn of(color: Rgba) -> Hsv {
        let (r, g, b) = (f32::from(color.r) / 255.0, f32::from(color.g) / 255.0, f32::from(color.b) / 255.0);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let span = max - min;
        let h = if span == 0.0 {
            0.0
        } else if max == r {
            60.0 * ((g - b) / span).rem_euclid(6.0)
        } else if max == g {
            60.0 * ((b - r) / span + 2.0)
        } else {
            60.0 * ((r - g) / span + 4.0)
        };
        Hsv { h, s: if max == 0.0 { 0.0 } else { span / max }, v: max }
    }

    pub fn color(self) -> Rgba {
        let (s, v) = (self.s.clamp(0.0, 1.0), self.v.clamp(0.0, 1.0));
        let sector = self.h.rem_euclid(360.0) / 60.0;
        let chroma = v * s;
        let x = chroma * (1.0 - (sector % 2.0 - 1.0).abs());
        let (r, g, b) = match sector as u8 {
            0 => (chroma, x, 0.0),
            1 => (x, chroma, 0.0),
            2 => (0.0, chroma, x),
            3 => (0.0, x, chroma),
            4 => (x, 0.0, chroma),
            _ => (chroma, 0.0, x),
        };
        let channel = |c: f32| ((c + v - chroma) * 255.0).round() as u8;
        Rgba::rgb(channel(r), channel(g), channel(b))
    }
}

impl Rgba {
    pub const WHITE: Rgba = Rgba::rgb(255, 255, 255);
    pub const BLACK: Rgba = Rgba::rgb(0, 0, 0);
    pub const TRANSPARENT: Rgba = Rgba { r: 0, g: 0, b: 0, a: 0.0 };

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    pub const fn new(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// The same colour at another opacity.
    pub fn alpha(self, a: f32) -> Self {
        Self { a: a.clamp(0.0, 1.0), ..self }
    }

    /// Moves every channel towards white (`amount` > 0) or black (`amount` < 0).
    pub fn shade(self, amount: f32) -> Self {
        let mix = |c: u8| {
            let c = f32::from(c);
            let target = if amount >= 0.0 { 255.0 } else { 0.0 };
            (c + (target - c) * amount.abs().min(1.0)).round() as u8
        };
        Self { r: mix(self.r), g: mix(self.g), b: mix(self.b), a: self.a }
    }

    /// `#RRGGBB`, or `#RRGGBBAA` when the colour is not opaque.
    pub fn to_hex(self) -> String {
        let alpha = (self.a.clamp(0.0, 1.0) * 255.0).round() as u8;
        if alpha == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            format!("#{:02X}{:02X}{:02X}{alpha:02X}", self.r, self.g, self.b)
        }
    }

    /// Relative luminance as WCAG defines it, 0 (black) to 1 (white).
    pub fn luminance(self) -> f32 {
        let linear = |c: u8| {
            let c = f32::from(c) / 255.0;
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * linear(self.r) + 0.7152 * linear(self.g) + 0.0722 * linear(self.b)
    }

    /// WCAG contrast ratio against `other`, 1 (same) to 21 (black on white).
    pub fn contrast(self, other: Rgba) -> f32 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// This colour if it already stands out against `background` by `ratio`; otherwise
    /// the nearest step towards white or black, whichever the background is far from,
    /// that does. The hue is kept as long as it can be.
    pub fn readable_on(self, background: Rgba, ratio: f32) -> Rgba {
        let towards = if background.luminance() < 0.4 { 1.0 } else { -1.0 };
        (0..=20)
            .map(|step| self.shade(towards * step as f32 * 0.05))
            .find(|candidate| candidate.contrast(background) >= ratio)
            .unwrap_or(if towards > 0.0 { Rgba::WHITE } else { Rgba::BLACK })
    }

    /// A colour from hue (degrees), saturation and lightness (0..1).
    pub fn hsl(hue: f32, saturation: f32, lightness: f32) -> Rgba {
        let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
        let sector = hue.rem_euclid(360.0) / 60.0;
        let x = chroma * (1.0 - (sector % 2.0 - 1.0).abs());
        let (r, g, b) = match sector as u8 {
            0 => (chroma, x, 0.0),
            1 => (x, chroma, 0.0),
            2 => (0.0, chroma, x),
            3 => (0.0, x, chroma),
            4 => (x, 0.0, chroma),
            _ => (chroma, 0.0, x),
        };
        let lift = lightness - chroma / 2.0;
        let channel = |v: f32| ((v + lift) * 255.0).round().clamp(0.0, 255.0) as u8;
        Rgba::rgb(channel(r), channel(g), channel(b))
    }
}

/// Reads a colour the way people type one: `#RGB`, `#RRGGBB`, `#RRGGBBAA`, with or
/// without the `#`; `rgb(r, g, b)`, `rgba(r, g, b, a)`; or just `r, g, b`.
pub fn parse_color(text: &str) -> Option<Rgba> {
    let text = text.trim();
    let lower = text.to_ascii_lowercase();
    let inside = lower.strip_prefix("rgba").or_else(|| lower.strip_prefix("rgb")).map(|rest| rest.trim());
    if let Some(list) = inside.and_then(|rest| rest.strip_prefix('(')).and_then(|rest| rest.strip_suffix(')')) {
        return parse_channels(list);
    }
    if lower.contains([',', ' ']) {
        return parse_channels(&lower);
    }
    parse_hex(lower.strip_prefix('#').unwrap_or(&lower))
}

fn parse_hex(digits: &str) -> Option<Rgba> {
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
    let nibble = |at: usize| u8::from_str_radix(&digits[at..at + 1], 16).ok().map(|n| n * 17);
    match digits.len() {
        3 => Some(Rgba::rgb(nibble(0)?, nibble(1)?, nibble(2)?)),
        6 => Some(Rgba::rgb(byte(0)?, byte(2)?, byte(4)?)),
        8 => Some(Rgba::new(byte(0)?, byte(2)?, byte(4)?, f32::from(byte(6)?) / 255.0)),
        _ => None,
    }
}

/// `r, g, b` with an optional alpha that is either 0..1 or a percentage.
fn parse_channels(list: &str) -> Option<Rgba> {
    let parts: Vec<&str> = list.split([',', ' ', '/']).map(str::trim).filter(|p| !p.is_empty()).collect();
    let channel = |text: &str| text.parse::<u16>().ok().filter(|v| *v <= 255).map(|v| v as u8);
    let alpha = |text: &str| match text.strip_suffix('%') {
        Some(percent) => percent.parse::<f32>().ok().map(|p| p / 100.0),
        None => text.parse::<f32>().ok(),
    };
    match parts.as_slice() {
        [r, g, b] => Some(Rgba::rgb(channel(r)?, channel(g)?, channel(b)?)),
        [r, g, b, a] => Some(Rgba::new(channel(r)?, channel(g)?, channel(b)?, alpha(a).filter(|a| (0.0..=1.0).contains(a))?)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_survives_the_way_to_the_picker_and_back() {
        for color in
            [Rgba::rgb(0x9D, 0xB8, 0xFF), Rgba::rgb(255, 128, 0), Rgba::rgb(10, 20, 30), Rgba::WHITE, Rgba::BLACK, Rgba::rgb(7, 200, 7)]
        {
            assert_eq!(Hsv::of(color).color(), color);
        }
        assert_eq!(Hsv { h: 0.0, s: 1.0, v: 1.0 }.color(), Rgba::rgb(255, 0, 0));
        assert_eq!(Hsv { h: 120.0, s: 1.0, v: 1.0 }.color(), Rgba::rgb(0, 255, 0));
        assert_eq!(Hsv { h: 360.0, s: 1.0, v: 1.0 }.color(), Rgba::rgb(255, 0, 0), "the far end of the hues is red again");
        assert_eq!(Hsv { h: 200.0, s: 0.5, v: 0.0 }.color(), Rgba::BLACK);
    }

    #[test]
    fn alpha_is_clamped_to_the_unit_range() {
        assert_eq!(Rgba::WHITE.alpha(3.0).a, 1.0);
        assert_eq!(Rgba::WHITE.alpha(-1.0).a, 0.0);
    }

    #[test]
    fn shade_moves_towards_white_or_black() {
        let mid = Rgba::rgb(100, 100, 100);
        assert_eq!(mid.shade(1.0), Rgba::rgb(255, 255, 255));
        assert_eq!(mid.shade(-1.0), Rgba::rgb(0, 0, 0));
        assert_eq!(mid.shade(0.5), Rgba::rgb(178, 178, 178));
    }

    #[test]
    fn colours_are_read_in_the_forms_people_type() {
        let orange = Some(Rgba::rgb(255, 128, 0));
        for text in ["#FF8000", "ff8000", " #ff8000 ", "rgb(255, 128, 0)", "RGB(255,128,0)", "255, 128, 0", "255 128 0"] {
            assert_eq!(parse_color(text), orange, "{text}");
        }
        assert_eq!(parse_color("#f80"), Some(Rgba::rgb(255, 136, 0)));
        assert_eq!(parse_color("#FF800080").map(|c| (c.r, (c.a * 100.0).round())), Some((255, 50.0)));
        assert_eq!(parse_color("rgba(255, 128, 0, 0.5)"), Some(Rgba::new(255, 128, 0, 0.5)));
        assert_eq!(parse_color("rgba(255, 128, 0, 50%)"), Some(Rgba::new(255, 128, 0, 0.5)));
    }

    #[test]
    fn what_is_not_a_colour_is_refused() {
        for text in ["", "#12", "#GGGGGG", "rgb(256, 0, 0)", "rgb(1, 2)", "1, 2, 3, 4, 5", "rgba(1, 2, 3, 7)", "blue"] {
            assert_eq!(parse_color(text), None, "{text}");
        }
    }

    #[test]
    fn a_colour_round_trips_through_its_hex_form() {
        for color in [Rgba::rgb(0x9D, 0xB8, 0xFF), Rgba::BLACK, Rgba::WHITE] {
            assert_eq!(parse_color(&color.to_hex()), Some(color));
        }
        assert_eq!(Rgba::new(255, 128, 0, 0.5).to_hex(), "#FF800080");
    }

    #[test]
    fn contrast_runs_from_one_to_twenty_one() {
        assert!((Rgba::WHITE.contrast(Rgba::BLACK) - 21.0).abs() < 0.01);
        assert_eq!(Rgba::rgb(40, 90, 200).contrast(Rgba::rgb(40, 90, 200)), 1.0);
    }

    #[test]
    fn a_colour_lost_in_its_background_is_pulled_out_of_it() {
        let panel = Rgba::rgb(53, 57, 109);
        let lost = Rgba::rgb(60, 70, 130);
        assert!(lost.contrast(panel) < 1.5);
        let found = lost.readable_on(panel, 4.5);
        assert!(found.contrast(panel) >= 4.5, "{found:?}");
        assert!(found.b > found.r, "still a blue: {found:?}");
    }

    #[test]
    fn a_colour_that_already_reads_well_is_left_alone() {
        let panel = Rgba::rgb(22, 24, 46);
        let accent = Rgba::rgb(0x9D, 0xB8, 0xFF);
        assert_eq!(accent.readable_on(panel, 4.5), accent);
    }

    #[test]
    fn on_a_light_background_a_pale_colour_darkens() {
        let paper = Rgba::rgb(243, 243, 243);
        let found = Rgba::rgb(220, 225, 255).readable_on(paper, 4.5);
        assert!(found.contrast(paper) >= 4.5 && found.luminance() < 0.3);
    }

    #[test]
    fn hsl_gives_the_primaries_and_the_greys() {
        assert_eq!(Rgba::hsl(0.0, 1.0, 0.5), Rgba::rgb(255, 0, 0));
        assert_eq!(Rgba::hsl(120.0, 1.0, 0.5), Rgba::rgb(0, 255, 0));
        assert_eq!(Rgba::hsl(240.0, 1.0, 0.5), Rgba::rgb(0, 0, 255));
        assert_eq!(Rgba::hsl(200.0, 0.0, 0.5), Rgba::rgb(128, 128, 128));
        assert_eq!(Rgba::hsl(720.0, 1.0, 0.5), Rgba::rgb(255, 0, 0));
    }
}
