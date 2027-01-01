//! Every icon of the window: flat white PNGs at twice their size on screen, from
//! the SVG beside each in `icons/`, recoloured here so one file serves every
//! theme. And the application's mark, which is drawn.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use iced::widget::canvas::{self, LineCap, Path, Stroke};
use iced::widget::image::{Handle, Image};
use iced::{mouse, Color, Point, Rectangle, Renderer, Size, Theme};

use crate::Message;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Glyph {
    Search,
    Settings,
    Edit,
    /// Leaning: the entry is free.
    Pin,
    /// Upright: it is pinned. The shape says it too, not the colour alone.
    Pinned,
    Delete,
    File,
    /// The same sheet, at the size of the other types.
    Files,
    All,
    Text,
    Code,
    Links,
    Images,
}

impl Glyph {
    /// The PNG, and its side on screen.
    fn source(self) -> (&'static [u8], f32) {
        match self {
            Self::Search => (include_bytes!("../icons/search.png"), 16.0),
            Self::Settings => (include_bytes!("../icons/settings.png"), 16.0),
            Self::Edit => (include_bytes!("../icons/edit.png"), 16.0),
            Self::Pin => (include_bytes!("../icons/pin.png"), 16.0),
            Self::Pinned => (include_bytes!("../icons/pinned.png"), 16.0),
            Self::Delete => (include_bytes!("../icons/delete.png"), 16.0),
            Self::File => (include_bytes!("../icons/file.png"), 30.0),
            Self::Files => (include_bytes!("../icons/files.png"), 16.0),
            Self::All => (include_bytes!("../icons/all.png"), 16.0),
            Self::Text => (include_bytes!("../icons/text.png"), 16.0),
            Self::Code => (include_bytes!("../icons/code.png"), 16.0),
            Self::Links => (include_bytes!("../icons/links.png"), 16.0),
            Self::Images => (include_bytes!("../icons/images.png"), 16.0),
        }
    }
}

pub fn icon(glyph: Glyph, color: Color) -> Image<Handle> {
    let side = glyph.source().1;
    Image::new(tinted(glyph, color)).width(side).height(side)
}

/// Kept once made: a handle built from raw pixels is a new picture to the
/// renderer each time, and this is asked for on every frame.
fn tinted(glyph: Glyph, color: Color) -> Handle {
    type Made = HashMap<(Glyph, [u8; 4]), Handle>;
    static MADE: LazyLock<Mutex<Made>> = LazyLock::new(Mutex::default);

    let [r, g, b, a] = color.into_rgba8();
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    made.entry((glyph, [r, g, b, a]))
        .or_insert_with(|| {
            let mut mask = image::load_from_memory(glyph.source().0)
                .expect("an embedded icon decodes")
                .into_rgba8();
            for pixel in mask.pixels_mut() {
                let cover = u16::from(pixel.0[3]) * u16::from(a) / 255;
                pixel.0 = [r, g, b, cover as u8];
            }
            Handle::from_rgba(mask.width(), mask.height(), mask.into_raw())
        })
        .clone()
}

/// The application's mark, from the geometry and colours `mark` rasterises
/// for the taskbar and the installers, so the two cannot drift apart. Brand
/// colours, not palette ones: a logo does not change with the theme. The rim
/// keeps its edge on Minuit, whose ground is close to the tile's own colour.
pub struct LogoMark {
    pub rim: Color,
}

impl canvas::Program<Message> for LogoMark {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        use crate::mark;

        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let side = bounds.width.min(bounds.height);
        let rgb = |[r, g, b]: [u8; 3], a: f32| Color::from_rgba8(r, g, b, a);

        let tile = Path::rounded_rectangle(
            Point::ORIGIN,
            Size::new(side, side),
            (side * mark::CORNER).into(),
        );
        frame.fill(&tile, rgb(mark::TILE, 1.0));
        frame.stroke(
            &tile,
            Stroke::default().with_color(self.rim).with_width(1.0),
        );

        // Each arc open on the right: it runs clockwise from 45° below the
        // horizontal, round the left, to 45° above it. Back to front, faded
        // copies first.
        for ((cx, cy), ink, opacity) in mark::ARCS {
            let c = Path::new(|b| {
                b.arc(canvas::path::Arc {
                    center: Point::new(side * cx, side * cy),
                    radius: side * mark::RING,
                    start_angle: iced::Radians(std::f32::consts::FRAC_PI_4),
                    end_angle: iced::Radians(7.0 * std::f32::consts::FRAC_PI_4),
                });
            });
            let stroke = Stroke::default()
                .with_color(rgb(ink, opacity))
                .with_width(side * 2.0 * mark::HALF_STROKE)
                .with_line_cap(LineCap::Round);
            frame.stroke(&c, stroke);
        }
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_icon_takes_its_colour_and_is_made_once() {
        for glyph in [
            Glyph::Search,
            Glyph::Settings,
            Glyph::Edit,
            Glyph::Pin,
            Glyph::Pinned,
            Glyph::Delete,
            Glyph::File,
            Glyph::Files,
            Glyph::All,
            Glyph::Text,
            Glyph::Code,
            Glyph::Links,
            Glyph::Images,
        ] {
            let color = Color::from_rgba8(200, 168, 106, 0.4);
            let handle = tinted(glyph, color);
            let Handle::Rgba { pixels, width, .. } = &handle else {
                panic!("raw pixels expected");
            };
            assert_eq!(*width as f32, glyph.source().1 * 2.0, "{glyph:?}");
            assert!(pixels.chunks(4).all(|p| p[..3] == [200, 168, 106]));
            assert_eq!(pixels.chunks(4).map(|p| p[3]).max(), Some(102));
            assert_eq!(pixels.chunks(4).map(|p| p[3]).min(), Some(0));
            assert_eq!(handle.id(), tinted(glyph, color).id());
        }
    }
}
