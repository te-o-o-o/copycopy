//! One line of text that ends in "…" when it is too long for its place.
//!
//! iced 0.14 clips a line in the middle of a letter and has no ellipsis. This
//! measures the text once, keeps the result with the widget, and measures again
//! only when the text, its look or the width changes — never per frame.

use std::borrow::Cow;
use std::ops::Range;

use iced::advanced::text::{self, Paragraph as _, Renderer as _, Span};
use iced::advanced::widget::{tree, Tree};
use iced::advanced::{layout, mouse, renderer, Layout, Widget};
use iced::{Color, Element, Font, Length, Point, Rectangle, Renderer, Size, Theme};

type Paragraph = <Renderer as text::Renderer>::Paragraph;

/// Everything the cut depends on. Compared to know whether to measure again.
#[derive(Debug, Clone, PartialEq)]
struct Key {
    text: String,
    hits: Vec<Range<usize>>,
    accent: Color,
    font: Font,
    size: f32,
    width: f32,
}

#[derive(Default)]
struct State {
    key: Option<Key>,
    paragraph: Paragraph,
}

pub struct Line<'a> {
    text: Cow<'a, str>,
    hits: Vec<Range<usize>>,
    accent: Color,
    color: Color,
    font: Font,
    size: f32,
}

pub fn line<'a>(text: impl Into<Cow<'a, str>>, size: f32, font: Font, color: Color) -> Line<'a> {
    Line {
        text: text.into(),
        hits: Vec::new(),
        accent: color,
        color,
        font,
        size,
    }
}

impl Line<'_> {
    /// Byte ranges of the text drawn in `accent`: what a search matched.
    pub fn hits(mut self, hits: Vec<Range<usize>>, accent: Color) -> Self {
        self.hits = hits;
        self.accent = accent;
        self
    }

    fn height(&self) -> f32 {
        (self.size * 1.4).round()
    }

    fn shape(&self, shown: &str, hits: &[Range<usize>]) -> Paragraph {
        let text = text::Text {
            content: (),
            bounds: Size::new(f32::INFINITY, self.height()),
            size: self.size.into(),
            line_height: text::LineHeight::Absolute(self.height().into()),
            font: self.font,
            align_x: text::Alignment::Default,
            align_y: iced::alignment::Vertical::Top,
            shaping: text::Shaping::Advanced,
            wrapping: text::Wrapping::None,
        };
        if hits.is_empty() {
            return Paragraph::with_text(text.with_content(shown));
        }
        let mut spans: Vec<Span<'_, (), Font>> = Vec::new();
        let mut at = 0;
        for hit in hits {
            // A hit past the cut is not drawn; one across it stops there.
            let (start, end) = (hit.start.min(shown.len()), hit.end.min(shown.len()));
            if start == end || !shown.is_char_boundary(end) {
                continue;
            }
            spans.push(Span::new(&shown[at..start]));
            spans.push(Span::new(&shown[start..end]).color(self.accent));
            at = end;
        }
        spans.push(Span::new(&shown[at..]));
        Paragraph::with_spans(text.with_content(&spans[..]))
    }

    /// The longest opening of the text that fits with its "…". A binary search
    /// rather than a hit test at the right edge, which would name the *start*
    /// of a right-to-left line.
    fn fit(&self, width: f32) -> Paragraph {
        let whole = self.shape(&self.text, &self.hits);
        if whole.min_width() <= width {
            return whole;
        }
        let ends: Vec<usize> = self.text.char_indices().map(|(at, _)| at).collect();
        let cut = |n: usize| {
            let kept = self.text[..ends[n]].trim_end_matches([' ', '\u{200d}']);
            format!("{kept}…")
        };
        let (mut low, mut high) = (0, ends.len() - 1);
        while low < high {
            let middle = (low + high).div_ceil(2);
            if self.shape(&cut(middle), &[]).min_width() <= width {
                low = middle;
            } else {
                high = middle - 1;
            }
        }
        // The "…" itself never takes the accent: the hits stop before it.
        let shown = cut(low);
        let end = shown.len() - '…'.len_utf8();
        let hits: Vec<Range<usize>> = (self.hits.iter())
            .filter(|h| h.start < end)
            .map(|h| h.start..h.end.min(end))
            .collect();
        self.shape(&shown, &hits)
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Line<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let size = limits.resolve(Length::Fill, Length::Shrink, Size::new(0.0, self.height()));
        let state = tree.state.downcast_mut::<State>();
        let key = Key {
            text: self.text.to_string(),
            hits: self.hits.clone(),
            accent: self.accent,
            font: self.font,
            size: self.size,
            width: size.width,
        };
        if state.key.as_ref() != Some(&key) {
            state.paragraph = self.fit(size.width);
            state.key = Some(key);
        }
        layout::Node::new(size)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        renderer.fill_paragraph(
            &state.paragraph,
            Point::new(bounds.x, bounds.y),
            self.color,
            *viewport,
        );
    }
}

impl<'a, Message: 'a> From<Line<'a>> for Element<'a, Message> {
    fn from(line: Line<'a>) -> Self {
        Element::new(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_line_is_cut_to_its_width_and_a_short_one_is_left_alone() {
        for long in [
            "a line far too long for the room it is given here",
            "明日の打ち合わせは10時からです。資料は共有フォルダにあります",
            "مرحبا بكم في هذا السطر الطويل جدا الذي لا يتسع له المكان",
            "👩🏽‍💻 🧑🏿‍🚀 👨‍👩‍👧‍👦 🏳️‍🌈 👩🏽‍💻 🧑🏿‍🚀 👨‍👩‍👧‍👦 🏳️‍🌈",
        ] {
            let l = line(long, 14.0, Font::DEFAULT, Color::WHITE)
                .hits(std::iter::once(0..4).collect(), Color::BLACK);
            let whole = l.shape(long, &[]).min_width();
            let cut = l.fit(120.0).min_width();
            assert!(whole > 120.0 && cut <= 120.0 && cut > 60.0, "{long}: {cut}");
        }
        let short = line("ok", 14.0, Font::DEFAULT, Color::WHITE);
        assert_eq!(
            short.fit(120.0).min_width(),
            short.shape("ok", &[]).min_width()
        );
    }
}
