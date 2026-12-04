//! The popup: header, filter tabs, virtualised list beside the preview.
//!
//! Layout rule: each band (header, tabs, row) is a fixed-height `container`
//! that **centres** its content vertically through `center_y`. A
//! `row.align_y(Center)` is not enough: it aligns children relative to each
//! other but leaves the row stuck to the top of its container.

use iced::widget::{
    canvas, checkbox, column, container, image, mouse_area, rich_text, row, scrollable, span, text,
    text_editor, text_input, Space,
};
use iced::{
    mouse, window, Background, Border, Color, ContentFit, Element, Font, Length, Padding, Point,
    Rectangle, Size,
};

use copycopy_core::highlight::Token;
use copycopy_core::ClipItem;

use crate::locale::Locale;
use crate::theme::{self as t, Palette};
use crate::{Message, Preview, State, PREVIEW_ID, SCROLL_ID, SEARCH_ID};

pub fn view(state: &State, _window: iced::window::Id) -> Element<'_, Message> {
    // Read once per frame and handed down: every function below draws with
    // it, and a theme switch is nothing more than the next frame using the
    // other one.
    let p = state.palette();
    let content = column![
        header(state, p),
        filters(state, p),
        hairline(p),
        body(state, p),
    ];

    // The card is on the outside and the handles inside: the window stays
    // opaque all the way to its own rim, and only what falls outside the
    // rounded corner is left to the desktop.
    container(resize_frame(content.into()))
        .width(Length::Fill)
        .height(Length::Fill)
        .style(t::card(p, state.card_radius()))
        .into()
}

/// The window has no decorations: these eight bands, invisible because they
/// let the card background through, provide the resize handles. They are placed
/// **by layout**, not as an overlay: a `stack` on top stopped rows from
/// repainting.
fn resize_frame(content: Element<'_, Message>) -> Element<'_, Message> {
    use window::Direction::*;

    let edge = Length::Fixed(t::EDGE);
    column![
        row![
            handle(NorthWest, edge, edge),
            handle(North, Length::Fill, edge),
            handle(NorthEast, edge, edge),
        ]
        .height(edge),
        row![
            handle(West, edge, Length::Fill),
            container(content).width(Length::Fill).height(Length::Fill),
            handle(East, edge, Length::Fill),
        ]
        .height(Length::Fill),
        row![
            handle(SouthWest, edge, edge),
            handle(South, Length::Fill, edge),
            handle(SouthEast, edge, edge),
        ]
        .height(edge),
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

fn handle<'a>(direction: window::Direction, width: Length, height: Length) -> Element<'a, Message> {
    use window::Direction::*;
    let cursor = match direction {
        North | South => mouse::Interaction::ResizingVertically,
        East | West => mouse::Interaction::ResizingHorizontally,
        NorthWest | SouthEast => mouse::Interaction::ResizingDiagonallyDown,
        NorthEast | SouthWest => mouse::Interaction::ResizingDiagonallyUp,
    };
    mouse_area(container(Space::new()).width(width).height(height))
        .interaction(cursor)
        .on_press(Message::ResizeFrom(direction))
        .into()
}

fn hairline<'a>(p: Palette) -> Element<'a, Message> {
    container(Space::new().height(Length::Fixed(1.0)))
        .width(Length::Fill)
        .style(t::separator(p))
        .into()
}

// ----------------------------------------------------------------- header

/// Hand-drawn magnifier: independent of which glyphs the font happens to have,
/// and crisp at every scale.
struct Magnifier {
    color: iced::Color,
}

impl canvas::Program<Message> for Magnifier {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let stroke = || {
            canvas::Stroke::default()
                .with_color(self.color)
                .with_width(1.5)
        };
        frame.stroke(&canvas::Path::circle(Point::new(6.5, 6.5), 5.0), stroke());
        frame.stroke(
            &canvas::Path::line(Point::new(10.4, 10.4), Point::new(14.2, 14.2)),
            stroke(),
        );
        vec![frame.into_geometry()]
    }
}

/// Pin marker, drawn for the same reason as the magnifier: full control of
/// size and colour, and no dependence on which glyphs a font happens to ship.
struct Pin {
    color: iced::Color,
    /// The card colour, to punch the hole in the head. Passed in rather than
    /// read from a constant: it changes with the theme.
    hole: iced::Color,
}

impl canvas::Program<Message> for Pin {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        // Teardrop silhouette: a round head closed by a point underneath. It
        // reads as a pin at 16 px, where a head on a straight needle reads as
        // a balloon.
        let head = Point::new(8.0, 6.4);
        frame.fill(&canvas::Path::circle(head, 5.0), self.color);
        frame.fill(
            &canvas::Path::new(|b| {
                b.move_to(Point::new(3.6, 9.0));
                b.line_to(Point::new(12.4, 9.0));
                b.line_to(Point::new(8.0, 17.0));
                b.close();
            }),
            self.color,
        );
        // Hollow centre, so the shape stays legible against a light row.
        frame.fill(&canvas::Path::circle(head, 1.9), self.hole);
        vec![frame.into_geometry()]
    }
}

/// The application's mark, from the geometry and colours `mark` rasterises
/// for the taskbar and the installers, so the two cannot drift apart.
///
/// Drawn rather than typeset, like every other glyph here: a bold monospace
/// face is not guaranteed on every system. Brand colours, not palette ones — a
/// logo does not change with the theme.
///
/// The tile is Minuit's card colour, so on that theme it would vanish into the
/// header: a hairline in the theme's outline colour keeps its edge.
struct LogoMark {
    rim: iced::Color,
}

impl canvas::Program<Message> for LogoMark {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        use crate::mark;

        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let side = bounds.width.min(bounds.height);
        let rgb = |[r, g, b]: [u8; 3], a: f32| iced::Color::from_rgba8(r, g, b, a);

        let tile = canvas::Path::rounded_rectangle(
            Point::ORIGIN,
            Size::new(side, side),
            (side * mark::CORNER).into(),
        );
        frame.fill(&tile, rgb(mark::TILE, 1.0));
        frame.stroke(
            &tile,
            canvas::Stroke::default()
                .with_color(self.rim)
                .with_width(1.0),
        );

        // Each arc open on the right: it runs clockwise from 45° below the
        // horizontal, round the left, to 45° above it. Back to front, faded
        // copies first.
        for ((cx, cy), ink, opacity) in mark::ARCS {
            let c = canvas::Path::new(|b| {
                b.arc(canvas::path::Arc {
                    center: Point::new(side * cx, side * cy),
                    radius: side * mark::RING,
                    start_angle: iced::Radians(std::f32::consts::FRAC_PI_4),
                    end_angle: iced::Radians(7.0 * std::f32::consts::FRAC_PI_4),
                });
            });
            let stroke = canvas::Stroke::default()
                .with_color(rgb(ink, opacity))
                .with_width(side * 2.0 * mark::HALF_STROKE)
                .with_line_cap(canvas::LineCap::Round);
            frame.stroke(&c, stroke);
        }
        vec![frame.into_geometry()]
    }
}

/// Settings button: a gear, which says "configuration" where three dots only say
/// "more". Eight square teeth around a hollow hub, drawn as one polygon.
struct GearMark {
    color: iced::Color,
    /// The header background, to punch the hub out of the wheel.
    hole: iced::Color,
}

impl canvas::Program<Message> for GearMark {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        const TEETH: usize = 8;
        const OUTER: f32 = 8.4;
        const INNER: f32 = 6.2;
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let centre = Point::new(bounds.width / 2.0, bounds.height / 2.0);
        // Four corners per tooth: two on the outer radius, two on the inner.
        // The half-step offset keeps a tooth centred on each axis.
        let steps = TEETH * 4;
        let step = std::f32::consts::TAU / steps as f32;
        let wheel = canvas::Path::new(|b| {
            for i in 0..steps {
                let angle = (i as f32 - 0.5) * step;
                let radius = if i % 4 < 2 { OUTER } else { INNER };
                let point = Point::new(
                    centre.x + radius * angle.cos(),
                    centre.y + radius * angle.sin(),
                );
                if i == 0 {
                    b.move_to(point);
                } else {
                    b.line_to(point);
                }
            }
            b.close();
        });
        frame.fill(&wheel, self.color);
        frame.fill(&canvas::Path::circle(centre, 2.6), self.hole);
        vec![frame.into_geometry()]
    }
}

/// The header's close button. Larger and bolder than the row cross, which has to
/// stay discreet next to every entry, and with rounded ends.
struct CloseMark {
    color: iced::Color,
}

impl canvas::Program<Message> for CloseMark {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let stroke = || {
            canvas::Stroke::default()
                .with_color(self.color)
                .with_width(2.0)
                .with_line_cap(canvas::LineCap::Round)
        };
        let (a, b) = (5.0, 15.0);
        frame.stroke(
            &canvas::Path::line(Point::new(a, a), Point::new(b, b)),
            stroke(),
        );
        frame.stroke(
            &canvas::Path::line(Point::new(b, a), Point::new(a, b)),
            stroke(),
        );
        vec![frame.into_geometry()]
    }
}

/// Theme switch. The glyph names the theme in use — a moon while dark, a sun
/// while light — which is what most applications have taught people to read.
struct ThemeMark {
    light: bool,
    ink: iced::Color,
    /// The header background, to carve the crescent out of a full disc.
    ground: iced::Color,
}

impl canvas::Program<Message> for ThemeMark {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let centre = Point::new(8.0, 8.0);
        if self.light {
            frame.fill(&canvas::Path::circle(centre, 3.0), self.ink);
            let ray = canvas::Stroke::default()
                .with_color(self.ink)
                .with_width(1.4);
            for i in 0..8 {
                let angle = i as f32 * std::f32::consts::FRAC_PI_4;
                let (sin, cos) = angle.sin_cos();
                frame.stroke(
                    &canvas::Path::line(
                        Point::new(8.0 + 5.0 * cos, 8.0 + 5.0 * sin),
                        Point::new(8.0 + 7.0 * cos, 8.0 + 7.0 * sin),
                    ),
                    ray,
                );
            }
        } else {
            frame.fill(&canvas::Path::circle(centre, 5.6), self.ink);
            frame.fill(
                &canvas::Path::circle(Point::new(10.6, 5.8), 4.8),
                self.ground,
            );
        }
        vec![frame.into_geometry()]
    }
}

/// Copy affordance: the two offset sheets everyone reads as "copy". Drawn like
/// the others, and here the reason is doubled — this one repeats on every row,
/// so a glyph whose weight shifts with the font would be visible as noise down
/// the whole list.
struct CopyMark {
    color: iced::Color,
}

impl canvas::Program<Message> for CopyMark {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let stroke = || {
            canvas::Stroke::default()
                .with_color(self.color)
                .with_width(1.3)
        };
        // The sheet behind is reduced to the corner that actually shows. A full
        // outline would draw its lines straight through the front sheet, and
        // masking them would mean painting the row background — which varies
        // with hover, selection and the copy flash, none of it known here.
        frame.stroke(
            &canvas::Path::new(|b| {
                b.move_to(Point::new(5.6, 3.4));
                b.line_to(Point::new(12.6, 3.4));
                b.line_to(Point::new(12.6, 10.4));
            }),
            stroke(),
        );
        frame.stroke(
            &canvas::Path::rectangle(Point::new(3.4, 5.6), Size::new(7.0, 7.0)),
            stroke(),
        );
        vec![frame.into_geometry()]
    }
}

/// Delete affordance. Drawn rather than a glyph: `×` and `✕` differ wildly in
/// weight from one font to the next, and this one has to stay discreet.
struct Cross {
    color: iced::Color,
}

impl canvas::Program<Message> for Cross {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let stroke = || {
            canvas::Stroke::default()
                .with_color(self.color)
                .with_width(1.6)
        };
        let (a, b) = (4.5, 11.5);
        frame.stroke(
            &canvas::Path::line(Point::new(a, a), Point::new(b, b)),
            stroke(),
        );
        frame.stroke(
            &canvas::Path::line(Point::new(b, a), Point::new(a, b)),
            stroke(),
        );
        vec![frame.into_geometry()]
    }
}

fn header(state: &State, p: Palette) -> Element<'_, Message> {
    let l = state.locale();
    // No `on_submit`: Enter goes through the global keyboard listener, or it
    // would be handled twice.
    let field = text_input(
        l.tr("Rechercher dans le presse-papier…", "Search the clipboard…"),
        &state.query,
    )
    .id(SEARCH_ID)
    .on_input(Message::Query)
    .size(13.5)
    .padding(0)
    .style(move |_theme, _status| text_input::Style {
        background: Background::Color(iced::Color::TRANSPARENT),
        border: Border::default(),
        icon: p.faint,
        placeholder: p.faint,
        value: p.bright,
        selection: t::alpha(p.accent, 0.35),
    });

    // The count, or for three seconds an error in its place — the one message
    // the window has to show, now that there is no footer to carry it.
    let (status, ink) = match &state.flash {
        Some((msg, at)) if at.elapsed().as_secs_f32() < 3.0 => (msg.clone(), p.bright),
        _ => {
            let n = state.history.len();
            (
                format!(
                    "{} {}",
                    copycopy_core::grouped(n),
                    plural(l, n, ("ÉLÉMENT", "ÉLÉMENTS"), ("ITEM", "ITEMS"))
                ),
                p.chrome,
            )
        }
    };

    let gap = || Space::new().width(Length::Fixed(14.0));

    // `mouse_area` lets the child capture first, so clicking the search field
    // will not start dragging the window.
    mouse_area(
        container(
            row![
                canvas(LogoMark { rim: p.outline })
                    .width(Length::Fixed(22.0))
                    .height(Length::Fixed(22.0)),
                gap(),
                canvas(Magnifier { color: p.faint })
                    .width(Length::Fixed(16.0))
                    .height(Length::Fixed(16.0)),
                gap(),
                field,
                gap(),
                // Bounded and clipped: an OS error can run long, and must not
                // squeeze the search field to nothing.
                container(
                    text(status)
                        .size(10.0)
                        .color(ink)
                        .wrapping(text::Wrapping::None),
                )
                .max_width(280)
                .clip(true),
                gap(),
                mouse_area(
                    canvas(ThemeMark {
                        light: p.light,
                        ink: p.faint,
                        ground: p.card,
                    })
                    .width(Length::Fixed(t::SLOT))
                    .height(Length::Fixed(t::SLOT)),
                )
                .interaction(mouse::Interaction::Pointer)
                .on_press(Message::ToggleTheme),
                gap(),
                mouse_area(
                    canvas(GearMark {
                        // Also lit while a new release waits: the settings
                        // are where it is installed.
                        color: if state.settings_open || state.update.is_some() {
                            p.accent
                        } else {
                            p.faint
                        },
                        hole: p.card,
                    })
                    .width(Length::Fixed(18.0))
                    .height(Length::Fixed(18.0)),
                )
                .interaction(mouse::Interaction::Pointer)
                .on_press(Message::ToggleSettings),
                gap(),
                // Closes the window, never the resident: quitting lives in the
                // settings, under its own name, so nobody stops capture by
                // reaching for the usual corner.
                mouse_area(
                    canvas(CloseMark { color: p.faint })
                        .width(Length::Fixed(20.0))
                        .height(Length::Fixed(20.0)),
                )
                .interaction(mouse::Interaction::Pointer)
                .on_press(Message::Close),
            ]
            .align_y(iced::Alignment::Center),
        )
        .width(Length::Fill)
        .center_y(Length::Fixed(t::HEADER_H))
        .padding(Padding::from([0, 16])),
    )
    .on_press(Message::DragWindow)
    .into()
}

// ------------------------------------------------------------------- list

/// Manual virtualisation: iced does not do it, but with fixed-height rows we
/// know exactly which ones are visible. That is what holds 100,000 entries at
/// 59 fps instead of collapsing from 5,000 onwards.
fn list(state: &State, p: Palette) -> Element<'_, Message> {
    let total = state.visible.len();
    if total == 0 {
        let l = state.locale();
        let msg = if state.history.is_empty() {
            l.tr(
                "Rien de capturé pour l'instant — copiez quelque chose",
                "Nothing captured yet — copy something",
            )
        } else if state.kind_filter.is_some() && state.query.trim().is_empty() {
            l.tr("Aucune entrée de ce type", "No entries of this type")
        } else {
            l.tr("Aucun résultat", "No results")
        };
        return container(text(msg).size(14.0).color(p.faint))
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into();
    }

    const MARGIN: usize = 3;
    let first = (state.scroll_y / t::ROW_H).floor().max(0.0) as usize;
    let visible = (state.viewport_h / t::ROW_H).ceil() as usize + MARGIN * 2;
    let skip = first.saturating_sub(MARGIN);
    let take = visible.min(total.saturating_sub(skip));
    let after = total.saturating_sub(skip + take);

    // Neither `spacing` nor vertical margin: the pitch from one row to the
    // next must be exactly ROW_H, otherwise the virtualisation spacers drift
    // away from the real scroll position.
    let fade = state
        .fade_out
        .interpolate_with(|v| v, std::time::Instant::now());
    let mut rows = column![];
    if skip > 0 {
        rows = rows.push(Space::new().height(Length::Fixed(skip as f32 * t::ROW_H)));
    }
    for index in skip..skip + take {
        let Some(item) = state.visible.get(index) else {
            continue;
        };
        let weight = if index == state.selected {
            1.0
        } else if index == state.left {
            fade
        } else {
            0.0
        };
        rows = rows.push(row_widget(
            item,
            index,
            weight,
            state.hovered == Some(index),
            state.copied.is_some_and(|c| c.id == item.id),
            state,
            p,
        ));
    }
    if after > 0 {
        rows = rows.push(Space::new().height(Length::Fixed(after as f32 * t::ROW_H)));
    }

    // Left margin only: on the right the scrollbar reserves its own through
    // `spacing`, otherwise it ends up touching the highlight. The left value is
    // chosen so both margins of the highlight come out equal, with the
    // scrollbar floating inside the right one.
    scrollable(rows.padding(Padding {
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        left: 12.0,
    }))
    .id(SCROLL_ID)
    .height(Length::Fill)
    .direction(scrollable::Direction::Vertical(
        scrollable::Scrollbar::new()
            .width(5)
            .scroller_width(5)
            .margin(3)
            .spacing(4),
    ))
    .style(move |theme, status| scrollable::Style {
        vertical_rail: scrollable::Rail {
            background: None,
            border: Border::default(),
            scroller: scrollable::Scroller {
                background: Background::Color(t::alpha(p.text, 0.13)),
                border: Border::default().rounded(3),
            },
        },
        ..scrollable::default(theme, status)
    })
    .on_scroll(Message::Scrolled)
    .into()
}

fn row_widget<'a>(
    item: &'a ClipItem,
    index: usize,
    selected: f32,
    hovered: bool,
    copied: bool,
    state: &'a State,
    p: Palette,
) -> Element<'a, Message> {
    let lit = selected > 0.5;
    let icon = state.icons.get(item.source.as_str());
    let missing = state.missing.get(&item.hash).copied().unwrap_or(0);

    // Always present, transparent when the row is neither selected nor pinned,
    // so the content width does not shift from one row to the next. A pinned
    // row is marked here and nowhere else: a wash over the whole row was tried,
    // and it made the list read as busy. The pin wins over the selection, whose
    // background already says which row has the focus.
    let accent = container(Space::new())
        .width(Length::Fixed(2.0))
        .height(Length::Fixed(26.0))
        .style(move |_| container::Style {
            background: if copied {
                Some(Background::Color(p.copied))
            } else if item.pinned {
                Some(Background::Color(p.pin))
            } else if selected > 0.0 {
                Some(Background::Color(t::alpha(p.accent, selected)))
            } else {
                None
            },
            ..Default::default()
        });

    // Plain letters, no pill: the type is read, not looked at. Grey like the
    // rest of the small print, until the row is selected.
    let badge = container(
        text(t::badge(item.kind))
            .size(10.0)
            .color(if lit { p.accent } else { p.chrome })
            .font(Font::MONOSPACE)
            .wrapping(text::Wrapping::None),
    )
    .center_x(Length::Fixed(22.0));

    let source = if item.source.is_empty() {
        "—"
    } else {
        item.source.as_str()
    };

    // Right-hand gutter: pin, copy, cross. All three are always laid out; only
    // what they contain is conditional, so the title always clips at the same
    // x instead of shifting when a row is hovered or pinned.
    let pin_slot: Element<'_, Message> = if item.pinned {
        canvas(Pin {
            color: p.pin,
            hole: p.card,
        })
        .width(Length::Fixed(t::SLOT))
        .height(Length::Fixed(t::SLOT))
        .into()
    } else {
        Space::new().width(Length::Fixed(t::SLOT)).into()
    };

    // On the selected row, and on the row under the pointer: the list stays
    // clean, and the row about to be acted on still says it can be copied.
    let copy_slot: Element<'_, Message> = if hovered || lit {
        mouse_area(
            canvas(CopyMark {
                color: if hovered { p.bright } else { p.faint },
            })
            .width(Length::Fixed(t::SLOT))
            .height(Length::Fixed(t::SLOT)),
        )
        .interaction(mouse::Interaction::Pointer)
        .on_press(Message::CopyRow(index))
        .into()
    } else {
        Space::new().width(Length::Fixed(t::SLOT)).into()
    };

    // Under the pointer only. Suppr does the same from the keyboard, and the
    // shortcut chips in the settings say so.
    let cross_slot: Element<'_, Message> = if hovered {
        mouse_area(
            canvas(Cross { color: p.bright })
                .width(Length::Fixed(t::SLOT))
                .height(Length::Fixed(t::SLOT)),
        )
        .interaction(mouse::Interaction::Pointer)
        .on_press(Message::Delete(index))
        .into()
    } else {
        Space::new().width(Length::Fixed(t::SLOT)).into()
    };

    // Faded when the files are gone: still listed, but no longer something to
    // reach for.
    let ink = if missing > 0 {
        p.faint
    } else if lit {
        p.bright
    } else {
        p.text
    };
    let title_font = Font {
        weight: iced::font::Weight::Semibold,
        ..Font::DEFAULT
    };
    let hits = state.hits.get(index).map_or(&[][..], Vec::as_slice);
    let title: Element<'_, Message> = if hits.is_empty() {
        text(item.preview.as_str())
            .size(14.0)
            .font(title_font)
            .color(ink)
            .wrapping(text::Wrapping::None)
            .into()
    } else {
        // What the search matched, in the accent: it tells why a row came up,
        // which a subsequence match does not make obvious.
        let title = item.preview.as_str();
        let mut spans: Vec<iced::advanced::text::Span<'_, (), Font>> = Vec::new();
        let mut at = 0;
        for hit in hits {
            spans.push(span(&title[at..hit.start]));
            spans.push(span(&title[hit.clone()]).color(p.accent));
            at = hit.end;
        }
        spans.push(span(&title[at..]));
        rich_text(spans)
            .size(14.0)
            .font(title_font)
            .color(ink)
            .wrapping(text::Wrapping::None)
            .into()
    };
    let preview = container(title)
        .width(Length::Fill)
        // Clipped at its own width, not the row's. `Wrapping::None` gives a text
        // widget the intrinsic width of its whole string, so without this the
        // preview draws straight over the gutter — the row's own clip only stops it
        // at the far edge.
        .clip(true);

    let l = state.locale();
    let words = text(match overflow(item, l) {
        Some(hint) => format!("{}  ·  {}  ·  {}", source, age(item, l), hint),
        None => format!("{}  ·  {}", source, age(item, l)),
    })
    .size(10.0)
    .color(p.chrome)
    .wrapping(text::Wrapping::None);

    // The icon of the application the entry was copied from when the platform
    // could learn one, otherwise a square in a colour of its own, so the same
    // application is recognised at a glance down the list. Nothing at all when
    // the source is unknown. Aligned with `align_y` because these are siblings
    // inside a line, not a band — a band centres with `center_y`.
    let mark: Option<Element<'_, Message>> = match icon {
        Some(handle) => Some(
            image(handle.clone())
                .width(Length::Fixed(t::SOURCE_ICON))
                .height(Length::Fixed(t::SOURCE_ICON))
                .into(),
        ),
        None if !item.source.is_empty() => {
            let colour = t::app_colour(&item.source);
            Some(
                container(Space::new())
                    .width(Length::Fixed(t::SOURCE_SWATCH))
                    .height(Length::Fixed(t::SOURCE_SWATCH))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(colour)),
                        border: Border::default().rounded(3),
                        ..Default::default()
                    })
                    .into(),
            )
        }
        None => None,
    };
    // A separate text, so the warning can take its own colour.
    let gone = (missing > 0).then(|| {
        let label = match item.payload {
            copycopy_core::Payload::Files(ref paths) if missing < paths.len() => format!(
                "  ·  {missing} {}",
                plural(
                    l,
                    missing,
                    ("introuvable", "introuvables"),
                    ("missing", "missing")
                )
            ),
            _ => format!("  ·  {}", l.tr("introuvable", "missing")),
        };
        text(label)
            .size(10.0)
            .color(p.tint_code)
            .wrapping(text::Wrapping::None)
    });
    // `None` pushes nothing: iced turns it into an empty element.
    let mark_gap = mark
        .is_some()
        .then(|| Space::new().width(Length::Fixed(5.0)));
    let meta_line: Element<'_, Message> = row![]
        .push(mark)
        .push(mark_gap)
        .push(words)
        .push(gone)
        .align_y(iced::Alignment::Center)
        .into();

    let meta = container(meta_line).width(Length::Fill).clip(true);

    let body = column![preview, meta].spacing(3);

    // Ranked, and the order is the whole point. The row being copied is almost
    // always the selected one — you press Enter on it — so with the selection
    // first the green was never reached: the confirmation came down to a thin
    // accent bar, and a copy read as nothing happening at all.
    let background = if copied {
        Some(Background::Color(t::alpha(p.copied, 0.38)))
    } else if selected > 0.0 {
        Some(Background::Color(t::alpha(p.selected, selected)))
    } else if hovered {
        Some(Background::Color(p.hover))
    } else {
        None
    };

    let content = row![
        Space::new().width(Length::Fixed(4.0)),
        accent,
        Space::new().width(Length::Fixed(14.0)),
        badge,
        Space::new().width(Length::Fixed(14.0)),
        body,
        Space::new().width(Length::Fixed(t::GUTTER_GAP)),
        pin_slot,
        Space::new().width(Length::Fixed(6.0)),
        copy_slot,
        Space::new().width(Length::Fixed(6.0)),
        cross_slot,
    ]
    .align_y(iced::Alignment::Center);

    let highlight = container(content)
        .width(Length::Fill)
        .center_y(Length::Fixed(t::ROW_H - 2.0 * t::ROW_GAP))
        .padding(Padding {
            top: 0.0,
            right: 10.0,
            bottom: 0.0,
            left: 0.0,
        })
        .clip(true)
        .style(move |_| container::Style {
            background,
            border: Border::default().rounded(t::ROW_RADIUS),
            ..Default::default()
        });

    // The row keeps exactly ROW_H, which the virtualisation maths relies on.
    // Only the highlight is shrunk, which is where the spacing comes from.
    let styled = container(highlight)
        .width(Length::Fill)
        .height(Length::Fixed(t::ROW_H))
        .padding(Padding::from([t::ROW_GAP, 0.0]));

    let area = mouse_area(styled)
        .on_press(Message::Select(index))
        .on_double_click(Message::Activate)
        .on_enter(Message::Hover(index))
        .on_exit(Message::Unhover(index));

    // Only images and file entries carry a real path to hand the OS (see
    // `drag.rs`), so only they pay for watching every pointer move over the
    // row — and only they get the hand, which says so before the row is
    // even pressed.
    //
    // `Pointer`, not `Grab`: Windows has no native open/closed-hand cursor,
    // so winit falls back to `IDC_SIZEALL` for `Grab`/`Grabbing` — the
    // four-way move arrows, which reads as a cross, not a hand. `Pointer`
    // maps to `IDC_HAND`, the actual pointing hand, and is what the rest of
    // the app already uses for anything clickable.
    //
    // Not when files are missing: the row says they are gone, and a drag
    // carrying only part of them, or nothing, would contradict it.
    if missing == 0
        && matches!(
            item.kind,
            copycopy_core::Kind::Image | copycopy_core::Kind::Files
        )
    {
        area.on_move(move |pos| Message::RowDragMoved(index, pos))
            .on_release(Message::RowDragReleased)
            .interaction(mouse::Interaction::Pointer)
            .into()
    } else {
        area.into()
    }
}

// ------------------------------------------------------------------ panel

/// The list and the detail panel, side by side. Proportions rather than fixed
/// widths, so resizing the window shares the room out instead of starving one
/// side; the list keeps the larger share, being what you navigate.
fn body(state: &State, p: Palette) -> Element<'_, Message> {
    row![
        container(list(state, p))
            .width(Length::FillPortion(62))
            .height(Length::Fill),
        container(Space::new().width(Length::Fixed(1.0)))
            .height(Length::Fill)
            .style(t::separator(p)),
        container(panel(state, p))
            .width(Length::FillPortion(38))
            .height(Length::Fill),
    ]
    .height(Length::Fill)
    .into()
}

/// The selected entry in full. Everything here reads `state.preview`, built
/// when the selection changed: nothing is loaded, counted or cut per frame.
fn panel(state: &State, p: Palette) -> Element<'_, Message> {
    let l = state.locale();
    if state.settings_open {
        return settings(state, p);
    }
    let Some(item) = state.visible.get(state.selected) else {
        return Space::new().width(Length::Fill).height(Length::Fill).into();
    };

    let source = if item.source.is_empty() {
        "—"
    } else {
        item.source.as_str()
    };
    let detail = match &state.preview {
        Preview::Text {
            chars, lines, lang, ..
        } => {
            let counts = format!(
                "{} {}  ·  {} {}",
                copycopy_core::grouped(*chars),
                l.tr("car.", "chars"),
                copycopy_core::grouped(*lines),
                plural(l, *lines, ("ligne", "lignes"), ("line", "lines"))
            );
            match lang {
                Some(lang) => format!("{}  ·  {counts}", lang.name()),
                None => counts,
            }
        }
        Preview::Image {
            size: Some((w, h)), ..
        } => format!("{w}×{h}"),
        Preview::Files(paths) => {
            let n = paths.len();
            format!(
                "{n} {}",
                plural(l, n, ("fichier", "fichiers"), ("file", "files"))
            )
        }
        _ => String::new(),
    };
    let mut caption = format!(
        "{}  ·  {}  ·  {}",
        t::badge(item.kind),
        source,
        age(item, l)
    );
    if !detail.is_empty() {
        caption.push_str("  ·  ");
        caption.push_str(&detail);
    }
    // Its own text, so it takes the colour the list gives the same word.
    let gone = match &state.preview {
        Preview::Files(paths) => {
            let n = paths.len();
            match paths.iter().filter(|(_, exists)| !exists).count() {
                0 => None,
                gone if gone == n => Some(format!(
                    "  ·  {}",
                    plural(
                        l,
                        n,
                        ("introuvable", "introuvables"),
                        ("missing", "missing")
                    )
                )),
                gone => Some(format!(
                    "  ·  {gone} {}",
                    plural(
                        l,
                        gone,
                        ("introuvable", "introuvables"),
                        ("missing", "missing")
                    )
                )),
            }
        }
        _ => None,
    };
    // While editing, the caption gives way to the two keys that end it.
    let caption = if state.editing.is_some() {
        if cfg!(target_os = "macos") {
            l.tr(
                "⌘↩ · copier  ·  esc · annuler",
                "⌘↩ · copy  ·  esc · cancel",
            )
        } else {
            l.tr(
                "ctrl-↩ · copier  ·  esc · annuler",
                "ctrl-↩ · copy  ·  esc · cancel",
            )
        }
        .to_string()
    } else {
        caption
    };
    let caption = container(
        row![text(caption.to_uppercase())
            .size(10.0)
            .color(p.chrome)
            .wrapping(text::Wrapping::None),]
        .push(gone.map(|gone| {
            text(gone.to_uppercase())
                .size(10.0)
                .color(p.tint_code)
                .wrapping(text::Wrapping::None)
        })),
    )
    .width(Length::Fill)
    .clip(true);
    let edit: Option<Element<'_, Message>> = match &state.preview {
        Preview::Text { .. } if state.can_edit() => Some(choice_pill(
            l.tr("Modifier", "Edit"),
            None,
            Message::ToggleEdit,
            state.editing.is_some(),
            p,
        )),
        // Cut previews only: editing the opening would lose the rest.
        Preview::Text { .. } => Some(
            text(l.tr("trop long pour être modifié ici", "too long to edit here"))
                .size(11.0)
                .color(p.faint)
                .into(),
        ),
        _ => None,
    };
    let caption = row![caption]
        .push(edit)
        .spacing(8)
        .align_y(iced::Alignment::Center);

    let content: Element<'_, Message> = match (&state.editing, &state.preview) {
        (Some(content), _) => editor(content, p),
        (None, preview) => match preview {
            Preview::Text {
                body,
                code,
                cut,
                links,
                tokens,
                masked,
                found,
                ..
            } => {
                let (font, size, line) = if *code {
                    (Font::MONOSPACE, 12.5, 1.75)
                } else {
                    (Font::DEFAULT, 13.0, 1.5)
                };
                let line = text::LineHeight::Relative(line);
                // `WordOrGlyph`, not the default `Word`: a URL with no spaces is a
                // single word, so plain word-wrapping never breaks it — it just
                // keeps growing past the frame instead. Falling back to a glyph
                // break is what actually keeps it inside the window.
                let content: Element<'_, Message> =
                    if links.is_empty() && tokens.is_empty() && masked.is_empty() {
                        text(body.as_str())
                            .size(size)
                            .line_height(line)
                            .font(font)
                            .color(p.text)
                            .width(Length::Fill)
                            .wrapping(text::Wrapping::WordOrGlyph)
                            .into()
                    } else {
                        rich_text(painted_spans(body, tokens, links, masked, p))
                            .size(size)
                            .line_height(line)
                            .font(font)
                            .color(p.text)
                            .width(Length::Fill)
                            .wrapping(text::Wrapping::WordOrGlyph)
                            .on_link_click(Message::OpenLink)
                            .into()
                    };
                let mut lines = column![content].spacing(10);
                if *cut {
                    lines = lines.push(
                        text(l.tr("… la suite n'est pas affichée", "… the rest is not shown"))
                            .size(11.0)
                            .color(p.faint),
                    );
                }
                framed(
                    lines.into(),
                    p.border,
                    p,
                    mask_footer(*found, state.masks(), l, p),
                )
            }
            // ScaleDown, never up: a small screenshot stays sharp at its real size
            // instead of being blown up into a blur.
            Preview::Image { handle, .. } => {
                container(image(handle.clone()).content_fit(ContentFit::ScaleDown))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .center_x(Length::Fill)
                    .center_y(Length::Fill)
                    .into()
            }
            Preview::Files(paths) => framed(
                iced::widget::Column::with_children(paths.iter().map(|(path, exists)| {
                    // Same fallback as the text preview: a path has few spaces,
                    // and word wrapping alone cut its end — the extension — off.
                    text(path.as_str())
                        .size(12.5)
                        .font(Font::MONOSPACE)
                        .color(if *exists { p.text } else { p.faint })
                        .width(Length::Fill)
                        .wrapping(text::Wrapping::WordOrGlyph)
                        .into()
                }))
                .spacing(6)
                .into(),
                // The rim takes the row's warning colour; the caption says it in
                // words, once, rather than every missing line repeating it.
                if paths.iter().any(|(_, exists)| !exists) {
                    p.tint_code
                } else {
                    p.border
                },
                p,
                None,
            ),
            Preview::Unavailable(why) => container(text(why.as_str()).size(12.0).color(p.faint))
                .height(Length::Fill)
                .into(),
            Preview::Empty => Space::new().height(Length::Fill).into(),
        },
    };

    // Text only: an image or a file list has nothing to mask.
    let masks = matches!(state.preview, Preview::Text { .. }).then(|| {
        let (emails, secrets) = state.masks();
        row![
            mask_box(
                l.tr("Masquer les e-mails au collage", "Hide emails on paste"),
                emails,
                Message::SetHideEmails,
                p
            ),
            mask_box(
                l.tr("Masquer les secrets au collage", "Hide secrets on paste"),
                secrets,
                Message::SetHideSecrets,
                p
            ),
        ]
        .spacing(16)
        .wrap()
        .vertical_spacing(6)
    });

    column![caption, content]
        .push(masks)
        .spacing(12)
        .padding(Padding::from([16, 18]))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// The preview body cut into plain and linked spans, from ranges found when the
/// preview was built. Links take the accent and an underline: colour alone
/// would not tell a link from a highlighted word.
/// Cuts `body` into the spans `rich_text` draws: a colour per token kind, and
/// a clickable link wherever one was found.
///
/// Both lists arrive sorted and free of overlap — `highlight` is tested for it
/// — so the work is to walk their boundaries together. A link wins over the
/// token underneath it: a URL sitting in a comment must stay clickable, and
/// losing the click to gain a shade of grey would be a bad trade.
fn painted_spans<'a>(
    body: &'a str,
    tokens: &[(std::ops::Range<usize>, Token)],
    links: &[std::ops::Range<usize>],
    masked: &[(std::ops::Range<usize>, copycopy_core::mask::Found)],
    p: Palette,
) -> Vec<iced::advanced::text::Span<'a, String, Font>> {
    let mut cuts: Vec<usize> =
        Vec::with_capacity((tokens.len() + links.len() + masked.len()) * 2 + 2);
    cuts.push(0);
    cuts.push(body.len());
    for range in tokens
        .iter()
        .map(|(r, _)| r)
        .chain(links.iter())
        .chain(masked.iter().map(|(r, _)| r))
    {
        cuts.push(range.start);
        cuts.push(range.end);
    }
    cuts.sort_unstable();
    cuts.dedup();

    let mut spans = Vec::with_capacity(cuts.len());
    for pair in cuts.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        let piece = &body[start..end];
        if piece.is_empty() {
            continue;
        }
        // A marker-style background over whatever colour the piece takes:
        // a password inside a link stays a link, and readable.
        let marker = masked
            .iter()
            .any(|(r, _)| r.start <= start && end <= r.end)
            .then(|| Background::Color(t::alpha(p.tint_code, 0.28)));
        let piece = if let Some(link) = links.iter().find(|l| l.start <= start && end <= l.end) {
            let address = &body[link.clone()];
            span(piece)
                .link(address.to_string())
                .underline(true)
                .color(p.accent)
        } else {
            match tokens
                .iter()
                .find(|(r, _)| r.start <= start && end <= r.end)
                .map(|(_, token)| ink(*token, p))
            {
                Some(colour) => span(piece).color(colour),
                None => span(piece),
            }
        };
        spans.push(piece.background_maybe(marker));
    }
    spans
}

/// Which of the palette's colours each kind takes. No new theme values: the
/// five badge tints plus `faint` already form a family in every theme, so the
/// highlighting follows a theme change without anyone choosing thirty colours.
fn ink(token: Token, p: Palette) -> iced::Color {
    match token {
        Token::Comment => p.faint,
        Token::Str => p.tint_url,
        Token::Number => p.tint_image,
        Token::Keyword => p.tint_text,
        Token::Tag => p.tint_code,
        Token::Key => p.tint_files,
    }
}

/// French agreement: singular for 0 and 1, as French counts them.
/// The word for `n` of something, in the interface's language: French takes
/// the singular up to one, English only at exactly one — "0 items".
fn plural<'a>(l: Locale, n: usize, fr: (&'a str, &'a str), en: (&'a str, &'a str)) -> &'a str {
    match l {
        Locale::Fr if n > 1 => fr.1,
        Locale::Fr => fr.0,
        Locale::En if n != 1 => en.1,
        Locale::En => en.0,
    }
}

/// How long ago the entry was copied, for the small print.
fn age(item: &ClipItem, l: Locale) -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(item.at)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    match secs {
        0..=4 => l.tr("à l'instant", "just now").to_string(),
        5..=59 => format!("{secs} s"),
        60..=3599 => format!("{} min", secs / 60),
        3600..=86399 => format!("{} h", secs / 3600),
        _ => format!("{} {}", secs / 86400, l.tr("j", "d")),
    }
}

/// What the row is not showing, worded from the count `core` gives.
fn overflow(item: &ClipItem, l: Locale) -> Option<String> {
    let n = item.overflow()?;
    let unit = match item.payload {
        copycopy_core::Payload::Files(_) => l.tr("fichiers", "files"),
        _ => l.tr("caractères", "characters"),
    };
    Some(format!("… {} {unit}", copycopy_core::grouped(n)))
}

/// The type filters, as tabs on their own band under the search: capitals, the
/// active one in the accent and underlined. Counts come from `refilter`, never
/// from here.
fn filters(state: &State, p: Palette) -> Element<'_, Message> {
    let l = state.locale();
    let mut tabs = row![].spacing(20).align_y(iced::Alignment::End);
    for (fr, en, kind) in crate::FILTERS {
        let label = l.tr(fr, en);
        let count = kind.map_or(state.counts.all, |k| state.counts.of(k));
        let active = state.kind_filter == kind;
        let ink = if active {
            p.accent
        } else if count == 0 {
            // Dimmed, never hidden: tabs must not shift as the content changes.
            t::alpha(p.faint, 0.55)
        } else {
            p.faint
        };
        let underline = container(Space::new())
            .width(Length::Fill)
            .height(Length::Fixed(2.0))
            .style(move |_| container::Style {
                background: active.then_some(Background::Color(p.accent)),
                ..Default::default()
            });
        // `Shrink` set after the children, on purpose: pushing a `Fill` child
        // turns a column `Fill`, and the tab would take the whole band. Shrunk
        // again, it is laid out at its text's width, and the `Fill` underline
        // stretches to exactly that.
        let tab = column![
            text(format!("{} {count}", label.to_uppercase()))
                .size(11.5)
                .color(ink),
            Space::new().height(Length::Fixed(7.0)),
            underline,
        ]
        .width(Length::Shrink);
        tabs = tabs.push(
            mouse_area(tab)
                .interaction(mouse::Interaction::Pointer)
                .on_press(Message::SetKindFilter(kind)),
        );
    }
    container(tabs)
        .width(Length::Fill)
        .align_bottom(Length::Fixed(t::FILTERS_H))
        .padding(Padding::from([0, 16]))
        .into()
}

/// A rounded choice, with an optional count. One control shared by the settings
/// and the type filters, so the two always look alike. An empty choice stays in
/// place, only dimmed: pills must not shift as the content changes.
fn choice_pill<'a>(
    label: &'static str,
    count: Option<usize>,
    on_press: Message,
    active: bool,
    p: Palette,
) -> Element<'a, Message> {
    let empty = count == Some(0) && !active;
    let ink = if active {
        p.text
    } else if empty {
        t::alpha(p.faint, 0.55)
    } else {
        p.faint
    };
    let mut content = row![text(label).size(12.5).color(ink)].align_y(iced::Alignment::Center);
    if let Some(n) = count {
        content = content.push(Space::new().width(Length::Fixed(6.0)));
        content = content.push(text(n.to_string()).size(11.0).color(t::alpha(ink, 0.7)));
    }
    mouse_area(
        container(content)
            .padding(Padding::from([4, 12]))
            .style(move |_| container::Style {
                background: active.then_some(Background::Color(t::alpha(p.accent, 0.18))),
                border: Border {
                    color: if active {
                        p.accent
                    } else if empty {
                        t::alpha(p.border, 0.5)
                    } else {
                        p.border
                    },
                    width: 1.0,
                    radius: 999.0.into(),
                },
                ..Default::default()
            }),
    )
    .interaction(mouse::Interaction::Pointer)
    .on_press(on_press)
    .into()
}

/// The settings, in the panel's place. Laid out like the preview — caption, then
/// a card — so opening them reads as the panel changing page, not as something
/// laid over the window.
fn settings(state: &State, p: Palette) -> Element<'_, Message> {
    let l = state.locale();
    let label = |fr: &'static str, en: &'static str| text(l.tr(fr, en)).size(11.0).color(p.faint);

    let pill = move |name: &'static str, on_press: Message, active: bool| {
        choice_pill(name, None, on_press, active, p)
    };
    // Each language named in itself: whoever cannot read the current one
    // still finds their own.
    let languages = row![
        pill("Français", Message::SetLocale(Locale::Fr), l == Locale::Fr),
        pill("English", Message::SetLocale(Locale::En), l == Locale::En),
    ]
    .spacing(8);
    let current = state.theme_mode();
    // One row per pair: four pills side by side overflow the panel.
    let theme_pill = move |name: &'static str, mode: crate::theme::Mode| {
        pill(name, Message::SetTheme(mode), current == mode)
    };
    let themes = column![
        row![
            theme_pill(l.tr("Sombre", "Dark"), crate::theme::Mode::Dark),
            theme_pill(l.tr("Clair", "Light"), crate::theme::Mode::Light),
        ]
        .spacing(8),
        row![
            theme_pill("Minuit", crate::theme::Mode::Minuit),
            theme_pill("Lavande", crate::theme::Mode::Lavande),
        ]
        .spacing(8),
        row![
            theme_pill(
                l.tr("Clinique sombre", "Clinique dark"),
                crate::theme::Mode::CliniqueDark,
            ),
            theme_pill(
                l.tr("Clinique clair", "Clinique light"),
                crate::theme::Mode::CliniqueLight,
            ),
        ]
        .spacing(8),
    ]
    .spacing(8);

    let hotkey = row![
        container(
            text(state.hotkey())
                .size(12.5)
                .font(Font::MONOSPACE)
                .color(p.text)
        )
        .padding(Padding::from([3, 10]))
        .style(move |_| container::Style {
            border: Border {
                color: p.border,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        }),
        Space::new().width(Length::Fixed(10.0)),
        text(l.tr("modifiable dans copycopy.conf", "set in copycopy.conf"))
            .size(11.5)
            .color(p.faint),
    ]
    .align_y(iced::Alignment::Center);

    // Offered only where it can work. Elsewhere the reason shows instead of a
    // switch that would do nothing.
    let paste: Element<'_, Message> = match copycopy_platform::paste::availability() {
        Ok(()) => column![
            row![
                pill(
                    l.tr("Activé", "On"),
                    Message::SetAutoPaste(true),
                    state.auto_paste()
                ),
                pill(
                    l.tr("Désactivé", "Off"),
                    Message::SetAutoPaste(false),
                    !state.auto_paste()
                ),
            ]
            .spacing(8),
            text(l.tr(
                "colle l'entrée copiée dans l'application où vous étiez",
                "pastes the copied entry into the application you came from",
            ))
            .size(11.5)
            .color(p.faint),
        ]
        .spacing(6)
        .into(),
        // `WordOrGlyph` + `Fill`: this reason routinely carries a path (a
        // network location, here), which needs the same fallback to glyph
        // wrapping as `data` below, and for the same reason — see there.
        Err(why) => {
            use copycopy_platform::paste::Unavailable;
            text(match why {
                Unavailable::Wayland => {
                    l.tr("indisponible sous Wayland", "not available under Wayland")
                }
                Unavailable::NoXServer => l.tr("aucun serveur X", "no X server"),
                Unavailable::Unsupported => l.tr(
                    "pas encore disponible sur ce système",
                    "not available on this system yet",
                ),
            })
            .size(11.5)
            .color(p.faint)
            .width(Length::Fill)
            .wrapping(text::Wrapping::WordOrGlyph)
            .into()
        }
    };

    // Same treatment: where the entry cannot be written — an executable living
    // on a network path, typically — the reason replaces the switch.
    let startup: Element<'_, Message> = match crate::autostart::availability(l) {
        Ok(()) => column![
            row![
                pill(
                    l.tr("Activé", "On"),
                    Message::SetAutostart(true),
                    state.autostart()
                ),
                pill(
                    l.tr("Désactivé", "Off"),
                    Message::SetAutostart(false),
                    !state.autostart()
                ),
            ]
            .spacing(8),
            text(l.tr(
                "copycopy attend en fond dès l'ouverture de session",
                "copycopy waits in the background from login",
            ))
            .size(11.5)
            .color(p.faint),
        ]
        .spacing(6)
        .into(),
        Err(reason) => text(reason)
            .size(11.5)
            .color(p.faint)
            .width(Length::Fill)
            .wrapping(text::Wrapping::WordOrGlyph)
            .into(),
    };

    // `WordOrGlyph`: a path has no spaces to word-wrap at, and on Windows it
    // routinely outgrows the panel width — without a fallback to glyph
    // breaking it just runs past the card's edge instead of onto a second
    // line.
    let data = text(state.data_dir.as_ref().map_or_else(
        || l.tr("introuvable", "not found").to_string(),
        |d| d.display().to_string(),
    ))
    .size(11.5)
    .font(Font::MONOSPACE)
    .color(p.text)
    .width(Length::Fill)
    .wrapping(text::Wrapping::WordOrGlyph);

    // The filters' names and order, so a cleanup reads as the tab it empties.
    // Armed, a pill turns accent and asks; the second press deletes.
    let purge_pill = move |name: &'static str, count: usize, purge: crate::Purge| {
        let armed = state.purge_armed == Some(purge);
        choice_pill(
            if armed {
                l.tr("Confirmer ?", "Confirm?")
            } else {
                name
            },
            Some(count),
            Message::Purge(purge),
            armed,
            p,
        )
    };
    let mut cleanup = row![].spacing(8);
    for (fr, en, kind) in crate::FILTERS {
        let name = l.tr(fr, en);
        let count = kind.map_or(state.purgeable.all, |k| state.purgeable.of(k));
        cleanup = cleanup.push(purge_pill(name, count, crate::Purge::Kind(kind)));
    }
    let cleanup = column![
        cleanup
            .push(purge_pill(
                l.tr("Introuvables", "Missing"),
                state.gone,
                crate::Purge::Gone,
            ))
            .wrap()
            .vertical_spacing(8),
        text(l.tr(
            "Les entrées épinglées sont toujours gardées",
            "Pinned entries are always kept",
        ))
        .size(11.5)
        .color(p.faint),
    ]
    .spacing(6);

    let quit = mouse_area(
        container(
            text(l.tr("Quitter copycopy", "Quit copycopy"))
                .size(12.5)
                .color(p.text),
        )
        .padding(Padding::from([6, 14]))
        .style(move |_| container::Style {
            border: Border {
                color: t::alpha(p.text, 0.35),
                width: 1.0,
                radius: 8.0.into(),
            },
            ..Default::default()
        }),
    )
    .interaction(mouse::Interaction::Pointer)
    .on_press(Message::Quit);

    let install = if crate::update::installable() {
        l.tr("Installer", "Install")
    } else {
        l.tr("Voir la version", "See the release")
    };
    let status: String = match (&state.update, state.updating) {
        (Some(v), true) => format!("{}{v}…", l.tr("Téléchargement de ", "Downloading ")),
        (Some(v), false) => format!(
            "{}{v}{}",
            l.tr("copycopy ", "copycopy "),
            l.tr(" est disponible", " is available")
        ),
        (None, _) if state.config.check_updates => l
            .tr(
                "copycopy vérifie chaque jour sur GitHub",
                "copycopy checks GitHub once a day",
            )
            .to_string(),
        (None, _) => l.tr("Aucune vérification", "No checks").to_string(),
    };
    let mut switches = row![
        pill(
            l.tr("Activé", "On"),
            Message::SetCheckUpdates(true),
            state.config.check_updates
        ),
        pill(
            l.tr("Désactivé", "Off"),
            Message::SetCheckUpdates(false),
            !state.config.check_updates
        ),
    ]
    .spacing(8);
    if state.update.is_some() && !state.updating {
        switches = switches.push(Space::new().width(Length::Fill)).push(pill(
            install,
            Message::InstallUpdate,
            true,
        ));
    }
    let updates = column![switches, text(status).size(11.5).color(p.faint)].spacing(6);

    let card = container(
        column![
            label("LANGUE", "LANGUAGE"),
            languages,
            Space::new().height(Length::Fixed(8.0)),
            label("THÈME", "THEME"),
            themes,
            Space::new().height(Length::Fixed(8.0)),
            label("RACCOURCI", "SHORTCUT"),
            hotkey,
            Space::new().height(Length::Fixed(8.0)),
            label("COLLAGE AUTOMATIQUE", "AUTO-PASTE"),
            paste,
            Space::new().height(Length::Fixed(8.0)),
            label("DÉMARRAGE", "STARTUP"),
            startup,
            Space::new().height(Length::Fixed(8.0)),
            label("TOUCHES", "KEYS"),
            shortcuts(p, l),
            Space::new().height(Length::Fixed(8.0)),
            label("DONNÉES", "DATA"),
            data,
            Space::new().height(Length::Fixed(8.0)),
            label("NETTOYAGE", "CLEANUP"),
            cleanup,
            Space::new().height(Length::Fixed(8.0)),
            label("MISES À JOUR", "UPDATES"),
            updates,
            Space::new().height(Length::Fixed(14.0)),
            row![
                text(concat!("copycopy v", env!("CARGO_PKG_VERSION"), " · MIT"))
                    .size(11.0)
                    .color(p.faint),
                Space::new().width(Length::Fill),
                quit,
            ]
            .align_y(iced::Alignment::Center),
        ]
        .spacing(8),
    )
    .padding(Padding::from([18, 18]))
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(Background::Color(p.frame)),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    });

    column![
        text(l.tr("RÉGLAGES", "SETTINGS")).size(11.0).color(p.faint),
        // Scrolls rather than squeezes: once the filter band took its share of
        // the height, the card no longer fitted and its last row — the quit
        // button — was crushed to a line.
        scrollable(container(card).padding(Padding {
            top: 2.0,
            right: 12.0,
            bottom: 24.0,
            left: 0.0,
        }))
        .height(Length::Fill)
        .direction(thin_scrollbar())
        .style(quiet_scroll(p)),
    ]
    .spacing(12)
    .padding(Padding {
        top: 14.0,
        right: 8.0,
        bottom: 10.0,
        left: 16.0,
    })
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// The frame around a text or file preview: flat, one step off the card, and
/// as tall as the panel allows, whatever the length of the entry. Long content scrolls inside.
fn framed<'a>(
    inner: Element<'a, Message>,
    rim: Color,
    p: Palette,
    footer: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let body = scrollable(container(inner).padding(Padding {
        top: 0.0,
        right: 12.0,
        bottom: 0.0,
        left: 0.0,
    }))
    .id(PREVIEW_ID)
    .height(Length::Fill)
    .direction(thin_scrollbar())
    .style(quiet_scroll(p));
    // Under the scrolling area, not inside it: it stays in view however long
    // the entry, and nothing in a scrollable ever has to draw it.
    let body = column![body].push(footer).spacing(10);

    container(body)
        .padding(Padding {
            top: 14.0,
            right: 4.0,
            bottom: 14.0,
            left: 14.0,
        })
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(p.frame)),
            border: Border {
                color: rim,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        })
        .into()
}

/// The keys that act on the selected entry, as a reminder in the settings:
/// nothing else in the window says that Suppr deletes. Not clickable here —
/// a copy button in the settings would copy an entry out of sight.
fn shortcuts<'a>(p: Palette, l: Locale) -> Element<'a, Message> {
    let chip = |label: &'static str| {
        container(text(label).size(10.0).color(p.key))
            .padding(Padding::from([5, 10]))
            .style(move |_| container::Style {
                border: Border {
                    color: p.outline,
                    width: 1.0,
                    radius: 5.0.into(),
                },
                ..Default::default()
            })
            .into()
    };
    row([
        l.tr("ENTER · COPIER", "ENTER · COPY"),
        l.tr("CTRL-B · ÉPINGLER", "CTRL-B · PIN"),
        if cfg!(target_os = "macos") {
            l.tr("⌘E · MODIFIER", "⌘E · EDIT")
        } else {
            l.tr("CTRL-E · MODIFIER", "CTRL-E · EDIT")
        },
        l.tr("SUPPR · SUPPRIMER", "DEL · DELETE"),
        l.tr("ESC · FERMER", "ESC · CLOSE"),
    ]
    .map(chip))
    .spacing(6)
    .wrap()
    .into()
}

/// The selected text, editable. Monospace and uncoloured: our highlighter works
/// on the whole text, iced's editor line by line, and no adapter exists yet.
fn editor(content: &text_editor::Content, p: Palette) -> Element<'_, Message> {
    use iced::keyboard::{key::Named, Key};
    text_editor(content)
        .id(crate::EDITOR_ID)
        .on_action(Message::EditAction)
        .font(Font::MONOSPACE)
        .size(12.5)
        .line_height(text::LineHeight::Relative(1.75))
        .height(Length::Fill)
        .padding(14)
        .wrapping(text::Wrapping::WordOrGlyph)
        // Plain Enter breaks the line, as in any editor; ⌘↩ / Ctrl+Enter copies.
        .key_binding(|press| {
            if press.key == Key::Named(Named::Enter) && press.modifiers.command() {
                Some(text_editor::Binding::Custom(Message::Activate))
            } else {
                text_editor::Binding::from_key_press(press)
            }
        })
        .style(move |_, status| text_editor::Style {
            background: Background::Color(p.frame),
            border: Border {
                color: if matches!(status, text_editor::Status::Focused { .. }) {
                    p.accent
                } else {
                    p.border
                },
                width: 1.0,
                radius: 6.0.into(),
            },
            placeholder: p.faint,
            value: p.text,
            selection: t::alpha(p.accent, 0.3),
        })
        .into()
}

/// The line at the foot of a text preview saying what the paste will do with
/// the emails and secrets the entry holds. None when it holds neither: no
/// empty band.
fn mask_footer<'a>(
    found: (usize, usize),
    masks: (bool, bool),
    l: Locale,
    p: Palette,
) -> Option<Element<'a, Message>> {
    let phrase = |n: usize, masked: bool, fr: (&str, &str), en: (&str, &str)| {
        let what = plural(l, n, fr, en);
        let how = match (masked, l, n > 1) {
            (true, Locale::Fr, false) => "masqué au collage",
            (true, Locale::Fr, true) => "masqués au collage",
            (false, Locale::Fr, false) => "collé en clair",
            (false, Locale::Fr, true) => "collés en clair",
            (true, Locale::En, _) => "masked on paste",
            (false, Locale::En, _) => "pasted as is",
        };
        format!("{n} {what} {how}")
    };
    let mut parts = Vec::new();
    if found.1 > 0 {
        parts.push(phrase(
            found.1,
            masks.1,
            ("secret", "secrets"),
            ("secret", "secrets"),
        ));
    }
    if found.0 > 0 {
        parts.push(phrase(
            found.0,
            masks.0,
            ("e-mail", "e-mails"),
            ("email", "emails"),
        ));
    }
    if parts.is_empty() {
        return None;
    }
    Some(text(parts.join("  ·  ")).size(10.0).color(p.faint).into())
}

fn mask_box<'a>(
    label: &'a str,
    checked: bool,
    on_toggle: fn(bool) -> Message,
    p: Palette,
) -> Element<'a, Message> {
    checkbox(checked)
        .label(label)
        .on_toggle(on_toggle)
        .size(14)
        .text_size(11.5)
        .spacing(6)
        .style(move |_, status| {
            let on = matches!(
                status,
                checkbox::Status::Active { is_checked: true }
                    | checkbox::Status::Hovered { is_checked: true }
                    | checkbox::Status::Disabled { is_checked: true }
            );
            checkbox::Style {
                background: Background::Color(if on { p.accent } else { Color::TRANSPARENT }),
                icon_color: p.card,
                border: Border {
                    color: if on { p.accent } else { p.outline },
                    width: 1.0,
                    radius: 3.0.into(),
                },
                text_color: Some(p.faint),
            }
        })
        .into()
}

/// The list's scrollbar, shared with the panel: thin, and only the scroller
/// drawn, so it never competes with the content.
fn thin_scrollbar() -> scrollable::Direction {
    scrollable::Direction::Vertical(
        scrollable::Scrollbar::new()
            .width(5)
            .scroller_width(5)
            .margin(3)
            .spacing(4),
    )
}

fn quiet_scroll(p: Palette) -> impl Fn(&iced::Theme, scrollable::Status) -> scrollable::Style {
    move |theme, status| scrollable::Style {
        vertical_rail: scrollable::Rail {
            background: None,
            border: Border::default(),
            scroller: scrollable::Scroller {
                background: Background::Color(t::alpha(p.text, 0.13)),
                border: Border::default().rounded(3),
            },
        },
        ..scrollable::default(theme, status)
    }
}
