//! Turns the look settings and the Windows appearance into the colours a scene paints with.

use crate::color::Rgba;
use crate::config::{Accent, Hex, IconColor, Look, Theme, Tint};

/// Contrast the accent must keep against the glass it is drawn on.
const READABLE: f32 = 4.5;

/// What Windows currently looks like. The System theme is derived from this, so
/// anything that recolours Windows recolours the panel in the same stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SystemLook {
    pub accent: Rgba,
    pub accent_light: Rgba,
    pub accent_dark: Rgba,
    /// Windows mode (the one the taskbar follows), not the app mode.
    pub dark: bool,
    /// "Show accent colour on Start and taskbar".
    pub colored_taskbar: bool,
    /// "Transparency effects".
    pub transparency: bool,
}

impl Default for SystemLook {
    fn default() -> Self {
        Self {
            accent: Rgba::rgb(0, 120, 212),
            accent_light: Rgba::rgb(153, 235, 255),
            accent_dark: Rgba::rgb(0, 62, 146),
            dark: true,
            colored_taskbar: false,
            transparency: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub light: bool,
    pub fg: Rgba,
    pub fg2: Rgba,
    pub fg3: Rgba,
    pub hover: Rgba,
    pub active: Rgba,
    pub selected: Rgba,
    pub selected_fg: Rgba,
    pub line: Rgba,
    pub well: Rgba,
    pub danger: Rgba,
    pub danger_fill: Rgba,
    /// Accent for glyphs and text.
    pub accent: Rgba,
    /// Folder icons: the accent, or the colour the user chose.
    pub icon: Rgba,
    /// Accent for fills: the open-folder mark, primary buttons.
    pub accent_fill: Rgba,
    pub on_accent: Rgba,
    pub switch_on: Rgba,
    pub switch_off: Rgba,
    /// Glass tint, without its opacity.
    pub tint: Rgba,
    /// Opaque surface for menus and dialogs.
    pub solid: Rgba,
    pub scrim: Rgba,
    pub bar_alpha: f32,
    pub win_alpha: f32,
    pub blur: f32,
    pub radius: f32,
    pub control_radius: f32,
    pub tile_radius: f32,
}

impl Tint {
    /// Glass tint and the matching opaque surface.
    pub const fn colors(self) -> (Rgba, Rgba) {
        match self {
            Tint::Indigo => (Rgba::rgb(22, 24, 46), Rgba::rgb(38, 41, 80)),
            Tint::Graphite => (Rgba::rgb(24, 24, 28), Rgba::rgb(46, 46, 54)),
            Tint::Plum => (Rgba::rgb(44, 22, 52), Rgba::rgb(68, 40, 80)),
            Tint::Ocean => (Rgba::rgb(14, 34, 52), Rgba::rgb(24, 54, 80)),
            Tint::Pine => (Rgba::rgb(18, 40, 34), Rgba::rgb(30, 62, 54)),
        }
    }
}

impl Accent {
    pub const fn color(self) -> Rgba {
        match self {
            Accent::Blue => Rgba::rgb(0x9D, 0xB8, 0xFF),
            Accent::Pink => Rgba::rgb(0xF2, 0xA7, 0xC8),
            Accent::Mint => Rgba::rgb(0xA6, 0xE3, 0xC8),
            Accent::Amber => Rgba::rgb(0xFF, 0xD2, 0x8A),
            Accent::Lilac => Rgba::rgb(0xC9, 0xB6, 0xFF),
            Accent::White => Rgba::WHITE,
        }
    }
}

const INK: Rgba = Rgba::rgb(24, 28, 60);
/// A tint brighter than this is written on in dark ink.
const PALE: f32 = 0.3;

fn dark_base() -> Palette {
    let (tint, solid) = Tint::Indigo.colors();
    let accent = Accent::Blue.color();
    Palette {
        light: false,
        fg: Rgba::rgb(0xF2, 0xF4, 0xFF),
        fg2: Rgba::rgb(0xD5, 0xDA, 0xF2),
        fg3: Rgba::rgb(0xDD, 0xE2, 0xFF),
        hover: Rgba::WHITE.alpha(0.12),
        active: Rgba::WHITE.alpha(0.22),
        selected: Rgba::WHITE.alpha(0.22),
        selected_fg: Rgba::rgb(0xF2, 0xF4, 0xFF),
        line: Rgba::WHITE.alpha(0.2),
        well: Rgba::WHITE.alpha(0.1),
        danger: Rgba::rgb(0xFF, 0x9E, 0x9E),
        danger_fill: Rgba::rgb(0xC8, 0x32, 0x3F),
        accent,
        icon: accent,
        accent_fill: accent,
        on_accent: Rgba::rgb(0x14, 0x1A, 0x44),
        switch_on: Rgba::rgb(0x5B, 0x7B, 0xE8),
        switch_off: Rgba::WHITE.alpha(0.25),
        tint,
        solid,
        scrim: Rgba::new(10, 12, 28, 0.6),
        bar_alpha: 0.62,
        win_alpha: 0.62,
        blur: 28.0,
        radius: 12.0,
        control_radius: 6.0,
        tile_radius: 6.0,
    }
}

/// The colours of Windows in light mode.
fn light_base() -> Palette {
    Palette {
        light: true,
        fg: Rgba::rgb(0x1F, 0x23, 0x33),
        fg2: Rgba::rgb(0x47, 0x4D, 0x66),
        fg3: Rgba::rgb(0x3A, 0x40, 0x58),
        hover: INK.alpha(0.08),
        active: INK.alpha(0.14),
        selected: INK.alpha(0.14),
        selected_fg: Rgba::rgb(0x1F, 0x23, 0x33),
        line: INK.alpha(0.16),
        well: INK.alpha(0.07),
        danger: Rgba::rgb(0xA1, 0x20, 0x1A),
        switch_off: INK.alpha(0.25),
        tint: Rgba::rgb(243, 243, 243),
        solid: Rgba::WHITE,
        ..dark_base()
    }
}

/// The System theme: Windows decides dark or light, the accent and whether glass is allowed.
fn system_base(sys: &SystemLook) -> Palette {
    if sys.dark {
        // With "accent colour on Start and taskbar" on, the taskbar wears the dark accent
        // shade; without it, the neutral dark of Windows 11.
        let tint = if sys.colored_taskbar { sys.accent_dark } else { Rgba::rgb(32, 32, 32) };
        Palette {
            tint,
            solid: tint.shade(0.08),
            accent: sys.accent_light,
            accent_fill: sys.accent_light,
            on_accent: Rgba::rgb(12, 14, 24),
            switch_on: sys.accent,
            ..dark_base()
        }
    } else {
        // Windows does not colour a light taskbar, so neither do we.
        Palette { accent: sys.accent_dark, accent_fill: sys.accent, on_accent: Rgba::WHITE, switch_on: sys.accent_dark, ..light_base() }
    }
}

impl Palette {
    /// The ground of a field that is typed into: a step away from the surface it lies
    /// on, so that it reads as a place for text and not as a hole.
    pub fn field(&self) -> Rgba {
        self.solid.shade(if self.light { -0.05 } else { 0.14 })
    }
}

pub fn palette(look: &Look, sys: &SystemLook) -> Palette {
    let base = match look.theme {
        Theme::System => system_base(sys),
        Theme::Dark => {
            let accent = look.accent_own.map_or(look.accent.color(), |own| own.0);
            // What is written on the accent stays readable whatever the accent is.
            let on_accent = dark_base().on_accent.readable_on(accent, READABLE);
            match look.tint_own {
                // A pale tint of one's own is written on in dark ink, as a light theme is.
                Some(Hex(tint)) if tint.luminance() > PALE => {
                    Palette { tint, solid: tint.shade(0.5), accent, accent_fill: accent, on_accent, ..light_base() }
                }
                Some(Hex(tint)) => Palette { tint, solid: tint.shade(0.09), accent, accent_fill: accent, on_accent, ..dark_base() },
                None => {
                    let (tint, solid) = look.tint.colors();
                    Palette { tint, solid, accent, accent_fill: accent, on_accent, ..dark_base() }
                }
            }
        }
    };
    // With transparency switched off in Windows the glass turns solid, as the taskbar does.
    let glass = look.theme != Theme::System || sys.transparency;
    // Whatever Windows was recoloured to, the accent stays legible on the panel.
    let accent = base.accent.readable_on(base.tint, READABLE);
    let icon = match look.icon_color {
        IconColor::Auto => accent,
        IconColor::Custom(color) => color,
    };
    Palette {
        accent,
        icon,
        bar_alpha: if glass { look.bar_opacity.as_f32() / 100.0 } else { 1.0 },
        win_alpha: if glass { look.win_opacity.as_f32() / 100.0 } else { 1.0 },
        blur: if glass { look.blur.as_f32() } else { 0.0 },
        radius: look.radius.as_f32(),
        ..base
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_of_ones_own_take_the_place_of_the_chosen_ones_and_stay_readable() {
        let sys = SystemLook::default();
        let mut look = Look { theme: Theme::Dark, ..Look::default() };
        look.tint_own = Some(Hex(Rgba::rgb(0x30, 0x10, 0x10)));
        look.accent_own = Some(Hex(Rgba::rgb(0x20, 0x20, 0x90)));
        let pal = palette(&look, &sys);
        assert_eq!(pal.tint, Rgba::rgb(0x30, 0x10, 0x10));
        assert!(!pal.light && pal.fg.contrast(pal.tint) >= READABLE);
        assert!(pal.accent.contrast(pal.tint) >= READABLE, "a dark accent is lifted until it shows on the tint");
        assert!(pal.on_accent.contrast(pal.accent_fill) >= READABLE, "and what is written on it is lifted too");

        look.tint_own = Some(Hex(Rgba::rgb(0xF0, 0xE8, 0xD0)));
        let pal = palette(&look, &sys);
        assert!(pal.light && pal.fg.contrast(pal.tint) >= READABLE, "a pale tint is written on in dark ink");
    }

    fn look(theme: Theme) -> Look {
        Look { theme, ..Look::default() }
    }

    #[test]
    fn the_dark_theme_uses_the_chosen_tint_and_accent() {
        let chosen = Look { tint: Tint::Ocean, accent: Accent::Amber, ..look(Theme::Dark) };
        let pal = palette(&chosen, &SystemLook::default());
        assert_eq!(pal.tint, Rgba::rgb(14, 34, 52));
        assert_eq!(pal.solid, Rgba::rgb(24, 54, 80));
        assert_eq!(pal.accent, Rgba::rgb(0xFF, 0xD2, 0x8A));
        assert_eq!(pal.icon, pal.accent, "icons wear the accent until told otherwise");
        assert!(!pal.light);
    }

    #[test]
    fn an_accent_lost_in_the_panel_colour_is_made_readable() {
        // A wallpaper tool recoloured Windows: every accent shade is the same dark blue.
        let navy = Rgba::rgb(52, 58, 110);
        let sys = SystemLook {
            accent: navy,
            accent_light: navy.shade(0.1),
            accent_dark: navy.shade(-0.1),
            colored_taskbar: true,
            ..SystemLook::default()
        };
        let pal = palette(&look(Theme::System), &sys);
        assert!(sys.accent_light.contrast(pal.tint) < 2.0, "the raw accent would be unreadable");
        assert!(pal.accent.contrast(pal.tint) >= 4.5 && pal.icon.contrast(pal.tint) >= 4.5);
    }

    #[test]
    fn a_chosen_icon_colour_is_used_as_it_is() {
        let pink = Rgba::rgb(255, 0, 128);
        let chosen = Look { icon_color: IconColor::Custom(pink), ..look(Theme::Dark) };
        let pal = palette(&chosen, &SystemLook::default());
        assert_eq!(pal.icon, pink);
        assert_ne!(pal.accent, pink, "the accent of buttons and sliders is not the icon colour");
    }

    #[test]
    fn the_system_theme_takes_its_accent_from_windows() {
        let sys = SystemLook { accent_light: Rgba::rgb(255, 120, 200), ..SystemLook::default() };
        let pal = palette(&look(Theme::System), &sys);
        assert_eq!(pal.accent, Rgba::rgb(255, 120, 200));
        assert_eq!(pal.accent_fill, Rgba::rgb(255, 120, 200));
    }

    #[test]
    fn a_coloured_taskbar_tints_the_panel_with_the_accent() {
        let plain = palette(&look(Theme::System), &SystemLook::default());
        let sys = SystemLook { colored_taskbar: true, accent_dark: Rgba::rgb(120, 20, 60), ..SystemLook::default() };
        let tinted = palette(&look(Theme::System), &sys);
        assert_eq!(plain.tint, Rgba::rgb(32, 32, 32));
        assert_eq!(tinted.tint, Rgba::rgb(120, 20, 60));
    }

    #[test]
    fn the_system_theme_follows_windows_light_mode() {
        let sys = SystemLook { dark: false, ..SystemLook::default() };
        let pal = palette(&look(Theme::System), &sys);
        assert!(pal.light);
        assert_eq!(pal.fg, Rgba::rgb(0x1F, 0x23, 0x33));
        assert_eq!(pal.accent, sys.accent_dark);
        assert_eq!(pal.tint, Rgba::rgb(243, 243, 243));
    }

    #[test]
    fn turning_transparency_off_in_windows_makes_the_system_theme_solid() {
        let sys = SystemLook { transparency: false, ..SystemLook::default() };
        let pal = palette(&look(Theme::System), &sys);
        assert_eq!((pal.bar_alpha, pal.win_alpha, pal.blur), (1.0, 1.0, 0.0));
        let own = palette(&look(Theme::Dark), &sys);
        assert_eq!(own.bar_alpha, 0.82, "an explicit theme keeps its own glass");
    }

    #[test]
    fn opacity_blur_and_radius_come_from_the_settings() {
        let mut chosen = look(Theme::Dark);
        chosen.bar_opacity = 82.into();
        chosen.win_opacity = 84.into();
        chosen.blur = 48.into();
        chosen.radius = 20.into();
        let pal = palette(&chosen, &SystemLook::default());
        assert_eq!((pal.bar_alpha, pal.win_alpha, pal.blur, pal.radius), (0.82, 0.84, 48.0, 20.0));
    }
}
