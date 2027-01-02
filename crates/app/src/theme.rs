use iced::{Background, Border, Color, Font, Theme};

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

/// Which palette is active. Lives in the configuration, so the choice survives
/// a restart. Picked in the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Standard, the default pair.
    Dark,
    Light,
    Minuit,
    Lavande,
    CliniqueDark,
    CliniqueLight,
}

impl Mode {
    pub fn palette(self) -> Palette {
        match self {
            Mode::Dark => DARK,
            Mode::Light => LIGHT,
            Mode::Minuit => MINUIT,
            Mode::Lavande => LAVANDE,
            Mode::CliniqueDark => CLINIQUE_DARK,
            Mode::CliniqueLight => CLINIQUE_LIGHT,
        }
    }

    /// The default pair holds the plain `dark` and `light`, so a configuration
    /// that never chose a named theme follows whatever the default is.
    pub fn name(self) -> &'static str {
        match self {
            Mode::Dark => "dark",
            Mode::Light => "light",
            Mode::Minuit => "minuit",
            Mode::Lavande => "lavande",
            Mode::CliniqueDark => "clinique-dark",
            Mode::CliniqueLight => "clinique-light",
        }
    }

    /// Anything else — including the purpledream, aalto and matrix themes
    /// older versions wrote — falls back to the default.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "dark" => Some(Mode::Dark),
            "light" => Some(Mode::Light),
            "minuit" => Some(Mode::Minuit),
            "lavande" => Some(Mode::Lavande),
            "clinique-dark" => Some(Mode::CliniqueDark),
            "clinique-light" => Some(Mode::CliniqueLight),
            _ => None,
        }
    }
}

/// Every colour the interface draws with.
///
/// A value rather than constants: constants cannot change while the program
/// runs, and switching theme has to be immediate. It is `Copy`, so style
/// closures capture it without borrowing anything.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    /// Which of iced's own themes the stock widgets take their defaults from.
    pub light: bool,
    /// The window itself, behind the list.
    pub card: Color,
    /// The window's rim, and the one around a theme's thumbnail.
    pub rim: Color,
    /// Ground of the preview and the settings, one soft step off the card.
    pub panel: Color,
    /// The selected row, the active tab, a button under the pointer.
    pub selected: Color,
    /// The list's rows.
    pub text: Color,
    /// The selected row, the preview, what is typed.
    pub bright: Color,
    /// Placeholder, icons, inactive tabs, small print. Readable on all three
    /// grounds: at least 4.5:1, see the test below.
    pub faint: Color,
    /// The one colour: switches, what a search matched, what is masked.
    pub accent: Color,
    /// Pinned entries, and nothing else: a warm tone found at a glance.
    pub pin: Color,
    /// Syntax colours.
    pub keyword: Color,
    pub string: Color,
    pub number: Color,
}

/// White, or black, at a given opacity: a rim that keeps the same weight over
/// any ground.
const fn veil(level: f32, a: f32) -> Color {
    Color {
        r: level,
        g: level,
        b: level,
        a,
    }
}

/// "Standard", dark: a misty blue-grey, far from black, one sky accent.
pub const DARK: Palette = Palette {
    light: false,
    card: rgb(0x34, 0x3A, 0x42),
    rim: veil(1.0, 0.08),
    panel: rgb(0x3B, 0x42, 0x4B),
    selected: rgb(0x47, 0x50, 0x5B),
    text: rgb(0xD5, 0xDA, 0xE0),
    bright: rgb(0xF4, 0xF6, 0xF8),
    faint: rgb(0xB9, 0xC1, 0xCB),
    accent: rgb(0xB5, 0xD3, 0xF0),
    pin: rgb(0xEC, 0xC8, 0x9A),
    keyword: rgb(0xB5, 0xD3, 0xF0),
    string: rgb(0xBD, 0xDC, 0xC6),
    number: rgb(0xD6, 0xC9, 0xEC),
};

/// "Standard", light.
pub const LIGHT: Palette = Palette {
    light: true,
    card: rgb(0xFF, 0xFF, 0xFF),
    rim: veil(0.0, 0.08),
    panel: rgb(0xF6, 0xF6, 0xF7),
    selected: rgb(0xED, 0xED, 0xEF),
    text: rgb(0x3A, 0x3A, 0x3E),
    bright: rgb(0x11, 0x11, 0x13),
    faint: rgb(0x66, 0x66, 0x6C),
    accent: rgb(0x2A, 0x6D, 0x73),
    pin: rgb(0xA0, 0x7A, 0x2C),
    keyword: rgb(0x2A, 0x6D, 0x73),
    string: rgb(0x4A, 0x66, 0x80),
    number: rgb(0x64, 0x5A, 0x80),
};

/// "Minuit", dark: indigo toned down to a blue-violet grey, one peach accent.
pub const MINUIT: Palette = Palette {
    light: false,
    card: rgb(0x22, 0x24, 0x35),
    rim: veil(1.0, 0.10),
    panel: rgb(0x29, 0x2C, 0x3F),
    selected: rgb(0x35, 0x39, 0x4F),
    text: rgb(0xCC, 0xCB, 0xD9),
    bright: rgb(0xF0, 0xEF, 0xF6),
    faint: rgb(0xA8, 0xA7, 0xBA),
    accent: rgb(0xEA, 0xA9, 0x9C),
    pin: rgb(0xDC, 0xC0, 0x8C),
    keyword: rgb(0xEA, 0xA9, 0x9C),
    string: rgb(0xA5, 0xC6, 0xD8),
    number: rgb(0xC4, 0xB7, 0xE0),
};

/// "Lavande", light: Minuit by day.
pub const LAVANDE: Palette = Palette {
    light: true,
    card: rgb(0xFB, 0xFA, 0xFF),
    rim: veil(0.0, 0.08),
    panel: rgb(0xF4, 0xF1, 0xFD),
    selected: rgb(0xE9, 0xE3, 0xFB),
    text: rgb(0x3A, 0x34, 0x62),
    bright: rgb(0x16, 0x13, 0x31),
    faint: rgb(0x5F, 0x59, 0x87),
    accent: rgb(0xB9, 0x38, 0x25),
    pin: rgb(0xE2, 0x51, 0x3C),
    keyword: rgb(0xB0, 0x2F, 0x1D),
    string: rgb(0x1F, 0x5F, 0xB8),
    number: rgb(0x6D, 0x3F, 0xC8),
};

/// "Clinique", dark: blue-grey graphite, one teal accent.
pub const CLINIQUE_DARK: Palette = Palette {
    light: false,
    card: rgb(0x0F, 0x11, 0x15),
    rim: veil(1.0, 0.08),
    panel: rgb(0x16, 0x1A, 0x22),
    selected: rgb(0x21, 0x27, 0x32),
    text: rgb(0xC9, 0xCF, 0xD9),
    bright: rgb(0xF1, 0xF4, 0xF8),
    faint: rgb(0x90, 0x98, 0xA5),
    accent: rgb(0x2D, 0xD4, 0xBF),
    pin: rgb(0xE0, 0xA5, 0x3E),
    keyword: rgb(0x2D, 0xD4, 0xBF),
    string: rgb(0x6F, 0xC9, 0x8F),
    number: rgb(0xC1, 0x9A, 0xE8),
};

/// "Clinique", light.
pub const CLINIQUE_LIGHT: Palette = Palette {
    light: true,
    card: rgb(0xFF, 0xFF, 0xFF),
    rim: veil(0.0, 0.08),
    panel: rgb(0xF5, 0xF8, 0xFA),
    selected: rgb(0xE6, 0xED, 0xF0),
    text: rgb(0x3A, 0x40, 0x49),
    bright: rgb(0x0A, 0x0C, 0x10),
    faint: rgb(0x5A, 0x61, 0x6C),
    accent: rgb(0x0B, 0x76, 0x6B),
    pin: rgb(0xB8, 0x86, 0x0B),
    keyword: rgb(0x0B, 0x76, 0x6B),
    string: rgb(0x1F, 0x6E, 0x42),
    number: rgb(0x7D, 0x43, 0xB5),
};

/// Geist, shipped with the binary (`fonts.rs`), so the window looks the same on
/// the three systems. What it lacks — CJK, emoji — falls back to the system.
pub const SANS: Font = Font::with_name("Geist");
pub const MEDIUM: Font = Font {
    weight: iced::font::Weight::Medium,
    ..SANS
};
pub const MONO: Font = Font::with_name("Geist Mono");

pub const ROW_H: f32 = 40.0;
/// The type filters, under the list.
pub const TYPES_H: f32 = 40.0;
/// The two frames at the top: the search, and where the entry comes from. One
/// height for both, or what is under them stops lining up.
pub const HEADING_H: f32 = 48.0;
/// The list keeps its width whatever the window does; the preview takes the rest.
pub const LIST_W: f32 = 450.0;
/// Rounded window. It only holds up on top of two other things: the window is
/// created `transparent`, and `root` clears the surface with a transparent
/// colour — otherwise iced paints the theme colour across the whole surface and
/// the curve ends up sitting on an opaque rectangle.
///
/// Eighteen pixels, against `EDGE` at eight: by the depth where the content
/// starts, the curve has come back within 3 px, and nothing but the card is
/// ever drawn in the corner.
pub const CARD_RADIUS: f32 = 18.0;
pub const PANEL_RADIUS: f32 = 11.0;
pub const ROW_RADIUS: f32 = 10.0;
/// Band around the rim carrying the resize handles, and the window's margin. It
/// is invisible because it lets the card background through: an undecorated
/// window gives no other affordance, so it must not get thinner.
pub const EDGE: f32 = 8.0;

/// The colour of the square above the preview, when the platform gave
/// no icon: one per application, the same from one run, and one release, to
/// the next. Chosen from the name with FNV-1a rather than `DefaultHasher`,
/// whose output Rust does not promise to keep. Mid-tones, so every one reads on
/// both the indigo and the white card.
pub fn app_colour(source: &str) -> Color {
    const COLOURS: [Color; 8] = [
        rgb(0x3B, 0x82, 0xF6),
        rgb(0xE0, 0x54, 0x8E),
        rgb(0xF5, 0x9E, 0x0B),
        rgb(0x10, 0xB9, 0x81),
        rgb(0x8B, 0x5C, 0xF6),
        rgb(0xEF, 0x6C, 0x35),
        rgb(0x06, 0xB6, 0xD4),
        rgb(0x84, 0xCC, 0x16),
    ];
    let hash = source.bytes().fold(0x811C_9DC5_u32, |h, b| {
        (h ^ u32::from(b.to_ascii_lowercase())).wrapping_mul(0x0100_0193)
    });
    COLOURS[hash as usize % COLOURS.len()]
}

pub fn alpha(color: Color, a: f32) -> Color {
    Color { a, ..color }
}

/// The card background, border included.
pub fn card(p: Palette, radius: f32) -> impl Fn(&Theme) -> iced::widget::container::Style {
    move |_theme| iced::widget::container::Style {
        background: Some(Background::Color(p.card)),
        border: Border {
            color: p.rim,
            width: 1.0,
            radius: radius.into(),
        },
        ..Default::default()
    }
}

/// What the surface is cleared with, under everything the card draws.
///
/// Rounded: transparent, so the desktop shows through outside the curve. The
/// card still paints `p.card` over every pixel inside it, so nothing of the
/// window itself turns see-through.
///
/// Square: the card colour. The clear colour then matches the card exactly and
/// no seam can show at the rim, which is what an opaque window wants.
pub fn root(p: Palette, rounded: bool) -> iced::theme::Style {
    iced::theme::Style {
        background_color: if rounded { Color::TRANSPARENT } else { p.card },
        text_color: p.text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_application_keeps_its_colour() {
        // Case does not matter, and two common sources do not collide.
        assert_eq!(app_colour("Firefox"), app_colour("firefox"));
        assert_ne!(app_colour("Firefox"), app_colour("Terminal"));
    }

    /// Small print is only calm if it can be read: 4.5:1 on every ground it
    /// lands on, in every theme.
    #[test]
    fn faint_text_stays_readable() {
        let light = |c: Color| {
            let f = |v: f32| match v {
                v if v <= 0.04045 => v / 12.92,
                v => ((v + 0.055) / 1.055).powf(2.4),
            };
            0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
        };
        for p in [DARK, LIGHT, MINUIT, LAVANDE, CLINIQUE_DARK, CLINIQUE_LIGHT] {
            for ground in [p.card, p.panel, p.selected] {
                let (a, b) = (light(p.faint), light(ground));
                let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                assert!(ratio >= 4.5, "{ratio:.2} on {ground:?}");
            }
            // The current tab, and the mask buttons under the preview.
            for ground in [p.panel, p.selected] {
                let (a, b) = (light(p.accent), light(ground));
                let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                assert!(ratio >= 4.5, "{ratio:.2} for the accent on {ground:?}");
            }
        }
    }
}
