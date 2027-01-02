//! The window: a menu on the left — search, types, virtualised list — and one
//! soft panel on the right, holding the preview or the settings.
//!
//! Layout rule: each band is a fixed-height `container` that **centres** its
//! content vertically through `center_y`. A `row.align_y(Center)` is not enough:
//! it aligns children relative to each other but leaves the row stuck to the top
//! of its container.

use iced::widget::{
    button, column, container, image, mouse_area, rich_text, row, scrollable, span, text,
    text_editor, text_input, tooltip, Space,
};
use iced::{mouse, window, Background, Border, ContentFit, Element, Font, Length, Padding, Theme};

use copycopy_core::highlight::Token;
use copycopy_core::{ClipItem, Kind};

use crate::glyph::{icon, Glyph};
use crate::line::line;
use crate::locale::Locale;
use crate::theme::{self as t, Palette};
use crate::{Message, Preview, State, PREVIEW_ID, SCROLL_ID, SEARCH_ID};

pub fn view(state: &State, _window: iced::window::Id) -> Element<'_, Message> {
    // Read once per frame and handed down: every function below draws with
    // it, and a theme switch is nothing more than the next frame using the
    // other one.
    let p = state.palette();
    // Every frame starts at the top, and every gap is 8: the list and the
    // preview begin at the same height, and the types end where it does.
    let menu = column![search(state, p), list(state, p), types(state, p)]
        .spacing(8)
        .width(t::LIST_W);
    let panel = if state.settings_open {
        frame(crate::settings::view(state, p), p).into()
    } else {
        preview(state, p)
    };

    // The card is on the outside and the handles inside: the window stays
    // opaque all the way to its own rim, and only what falls outside the
    // rounded corner is left to the desktop.
    container(resize_frame(row![menu, panel].spacing(8).into()))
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

// ------------------------------------------------------------------ parts

/// A soft ground on the right of the menu, filling what it is given.
fn frame<'a>(
    content: impl Into<Element<'a, Message>>,
    p: Palette,
) -> container::Container<'a, Message> {
    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| filled(p.panel, t::PANEL_RADIUS))
}

pub fn filled(ground: iced::Color, radius: f32) -> container::Style {
    container::Style {
        background: Some(Background::Color(ground)),
        border: Border::default().rounded(radius),
        ..Default::default()
    }
}

/// A button with no outline: a soft ground under the pointer, or when `on`.
fn quiet(
    p: Palette,
    on: bool,
    ink: iced::Color,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let over = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: (on || over).then_some(Background::Color(p.selected)),
            text_color: if on || over { p.bright } else { ink },
            border: Border::default().rounded(9.0),
            ..Default::default()
        }
    }
}

/// What a control does, shown once the pointer stays on it.
fn hint<'a>(
    control: impl Into<Element<'a, Message>>,
    says: impl text::IntoFragment<'a>,
    side: tooltip::Position,
    p: Palette,
) -> Element<'a, Message> {
    tooltip(
        control,
        container(text(says).size(12.0).color(p.bright)).padding(Padding::from([4, 8])),
        side,
    )
    .gap(4)
    .delay(std::time::Duration::from_millis(500))
    .style(move |_| container::Style {
        border: Border {
            color: p.rim,
            width: 1.0,
            radius: 7.0.into(),
        },
        ..filled(p.selected, 7.0)
    })
    .into()
}

fn icon_button<'a>(
    glyph: Glyph,
    color: iced::Color,
    says: &'a str,
    on_press: Message,
    p: Palette,
) -> Element<'a, Message> {
    hint(
        button(container(icon(glyph, color)).center(30.0))
            .padding(0)
            .on_press(on_press)
            .style(quiet(p, false, p.faint)),
        says,
        tooltip::Position::Bottom,
        p,
    )
}

/// A word to press: "Undo", "Open the link".
pub fn link_button<'a>(says: &'a str, on_press: Message, p: Palette) -> Element<'a, Message> {
    link_button_in(p.bright, says, on_press, p)
}

/// The same, in a colour of its own.
fn link_button_in<'a>(
    ink: iced::Color,
    says: &'a str,
    on_press: Message,
    p: Palette,
) -> Element<'a, Message> {
    button(text(says).size(13.0).font(t::MEDIUM))
        .padding(Padding::from([5, 8]))
        .on_press(on_press)
        .style(move |theme, status| button::Style {
            text_color: ink,
            ..quiet(p, false, ink)(theme, status)
        })
        .into()
}

/// One of a few choices on a line: the types, the settings' sections. The one
/// in use takes the theme's colour, and nothing else on the line does.
pub fn tab<'a>(
    content: impl Into<Element<'a, Message>>,
    on: bool,
    dim: bool,
    on_press: Message,
    p: Palette,
) -> iced::widget::Button<'a, Message> {
    button(content)
        .padding(Padding::from([5, 8]))
        .on_press(on_press)
        .style(move |theme, status| {
            let style = quiet(p, on, tab_ink(false, dim, p))(theme, status);
            if on {
                button::Style {
                    text_color: p.accent,
                    ..style
                }
            } else {
                style
            }
        })
}

fn tab_ink(on: bool, dim: bool, p: Palette) -> iced::Color {
    match (on, dim) {
        (true, _) => p.accent,
        (false, true) => t::alpha(p.faint, 0.6),
        (false, false) => p.faint,
    }
}

// ------------------------------------------------------------------- menu

fn search(state: &State, p: Palette) -> Element<'_, Message> {
    let l = state.locale();
    let deleted = state.doomed.is_some();
    // No `on_submit`: Enter goes through the global keyboard listener, or it
    // would be handled twice.
    let field = text_input(l.tr("Rechercher", "Search"), &state.query)
        .id(SEARCH_ID)
        .on_input(Message::Query)
        .size(15.0)
        .padding(0)
        .style(move |_theme, _status| text_input::Style {
            background: Background::Color(iced::Color::TRANSPARENT),
            border: Border::default(),
            icon: p.faint,
            placeholder: p.faint,
            value: p.bright,
            selection: t::alpha(p.accent, 0.35),
        });
    let undo = deleted.then(|| {
        row![
            text(l.tr("Supprimé", "Deleted")).size(13.0).color(p.faint),
            link_button(l.tr("Annuler", "Undo"), Message::Undo, p),
        ]
        .spacing(2)
        .align_y(iced::Alignment::Center)
    });
    // Also lit while a new release waits: the settings are where it is
    // installed.
    let gear = if state.settings_open || state.update.is_some() {
        p.accent
    } else {
        p.faint
    };
    let band = row![icon(Glyph::Search, p.faint)]
        .push(field)
        .push(undo)
        .push(icon_button(
            Glyph::Settings,
            gear,
            if state.update.is_some() {
                l.tr(
                    "Réglages, mise à jour disponible",
                    "Settings, update available",
                )
            } else {
                l.tr("Réglages", "Settings")
            },
            Message::ToggleSettings,
            p,
        ))
        .spacing(10)
        .align_y(iced::Alignment::Center);
    // `mouse_area` lets the child capture first, so clicking the search field
    // will not start dragging the window.
    mouse_area(frame(band, p).center_y(t::HEADING_H).padding(Padding {
        left: 12.0,
        right: 8.0,
        ..Padding::ZERO
    }))
    .on_press(Message::DragWindow)
    .into()
}

/// The type filters, in a frame of their own under the list. Counts come from
/// `refilter`, never from here; they show when the pointer stays on a tab.
fn types(state: &State, p: Palette) -> Element<'_, Message> {
    let l = state.locale();
    let mut tabs = row![].align_y(iced::Alignment::Center);
    for (i, (fr, en, kind)) in crate::FILTERS.into_iter().enumerate() {
        let count = kind.map_or(state.counts.all, |k| state.counts.of(k));
        if i > 0 {
            tabs = tabs.push(Space::new().width(Length::Fill));
        }
        let glyph = match kind {
            None => Glyph::All,
            Some(Kind::Text) => Glyph::Text,
            Some(Kind::Code) => Glyph::Code,
            Some(Kind::Url) => Glyph::Links,
            Some(Kind::Image) => Glyph::Images,
            Some(Kind::Files) => Glyph::Files,
        };
        // Dimmed, never hidden: tabs must not shift as the content changes.
        let (on, dim) = (state.kind_filter == kind, count == 0);
        let content = row![
            icon(glyph, tab_ink(on, dim, p)),
            text(l.tr(fr, en)).size(13.0)
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center);
        let tab =
            tab(content, on, dim, Message::SetKindFilter(kind), p).padding(Padding::from([5, 7]));
        let says = format!(
            "{} {}",
            copycopy_core::grouped(count),
            plural(l, count, ("élément", "éléments"), ("item", "items"))
        );
        tabs = tabs.push(hint(tab, says, tooltip::Position::Top, p));
    }
    mouse_area(
        frame(tabs, p)
            .center_y(t::TYPES_H)
            .padding(Padding::from([0, 5])),
    )
    .on_press(Message::DragWindow)
    .into()
}

/// Manual virtualisation: iced does not do it, but with fixed-height rows we
/// know exactly which ones are visible. That is what holds 100,000 entries at
/// 59 fps instead of collapsing from 5,000 onwards.
fn list(state: &State, p: Palette) -> Element<'_, Message> {
    let total = state.visible.len();
    if total == 0 {
        return empty(state, p);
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
        // No row is selected while the settings have the panel: nothing on
        // screen would be about it.
        let weight = if state.settings_open {
            0.0
        } else if index == state.selected {
            1.0
        } else if index == state.left && fade > 0.0 {
            fade
        } else if state.hovered == Some(index) {
            // Something to click, not yet the selection.
            0.4
        } else {
            0.0
        };
        rows = rows.push(row_widget(item, index, weight, state, p));
    }
    if after > 0 {
        rows = rows.push(Space::new().height(Length::Fixed(after as f32 * t::ROW_H)));
    }

    // The scrollbar floats over the content: without this lane it crosses the
    // end of the selected row.
    scrollable(container(rows).padding(Padding::ZERO.right(8)))
        .id(SCROLL_ID)
        .height(Length::Fill)
        .direction(thin_scrollbar())
        .style(quiet_scroll(p))
        .on_scroll(Message::Scrolled)
        .into()
}

fn empty(state: &State, p: Palette) -> Element<'_, Message> {
    let l = state.locale();
    let query = state.query.trim();
    let says = if state.history.is_empty() {
        l.tr(
            "Rien pour l'instant. Copiez quelque chose.",
            "Nothing yet. Copy something.",
        )
        .to_string()
    } else if query.is_empty() {
        l.tr("Rien de ce type", "Nothing of this type").to_string()
    } else {
        match l {
            Locale::Fr => format!("Rien pour « {query} »"),
            Locale::En => format!("Nothing for “{query}”"),
        }
    };
    let all = (!state.history.is_empty())
        .then(|| link_button(l.tr("Tout afficher", "Show all"), Message::ShowAll, p));
    container(
        column![text(says).size(14.0).color(p.bright)]
            .push(all)
            .spacing(6)
            .align_x(iced::Alignment::Center),
    )
    .center(Length::Fill)
    .padding(12)
    .into()
}

fn row_widget<'a>(
    item: &'a ClipItem,
    index: usize,
    selected: f32,
    state: &'a State,
    p: Palette,
) -> Element<'a, Message> {
    let missing = state.missing.get(&item.hash).copied().unwrap_or(0);
    // The number is the key that copies the row, so it follows what is on
    // screen and not the entry.
    let number = index
        .checked_sub(state.first_row())
        .filter(|n| *n < crate::NUMBERED)
        .map_or_else(String::new, |n| (n + 1).to_string());

    // As the paste will give it, like the preview. Only for the dozen rows on
    // screen; the matches are found again when masking moved them.
    let (emails, secrets) = state.masks();
    let title = copycopy_core::mask::mask(&item.preview, emails, secrets);
    let hits = match state.hits.get(index) {
        Some(hits) if title == item.preview => hits.clone(),
        Some(_) => crate::hits(&title, state.query.trim()),
        None => Vec::new(),
    };
    // Faded when the files are gone: still listed, but no longer something to
    // reach for. The preview says why.
    let ink = if missing > 0 {
        p.faint
    } else if selected > 0.5 {
        p.bright
    } else {
        p.text
    };
    let pin = (item.pinned).then(|| icon(Glyph::Pinned, p.pin));
    let content = row![
        text(number)
            .size(12.5)
            .color(if selected > 0.5 { p.accent } else { p.faint })
            .width(9.0),
        line(title, 14.0, t::SANS, ink).hits(hits, p.accent),
    ]
    .push(pin)
    .spacing(12)
    .align_y(iced::Alignment::Center);

    let styled = container(content)
        .width(Length::Fill)
        .center_y(t::ROW_H)
        .padding(Padding::from([0, 12]))
        .style(move |_| container::Style {
            background: (selected > 0.0).then(|| Background::Color(t::alpha(p.selected, selected))),
            border: Border::default().rounded(t::ROW_RADIUS),
            ..Default::default()
        });

    // `Pointer`, not `Grab`, even where a row can be dragged: Windows has no
    // open-hand cursor, so winit falls back to the four-way move arrows.
    let area = mouse_area(styled)
        .on_press(Message::Select(index))
        .on_release(Message::RowDragReleased)
        .on_double_click(Message::Activate)
        .on_enter(Message::Hover(index))
        .on_exit(Message::Unhover(index))
        .interaction(mouse::Interaction::Pointer);

    // Only images and file entries carry a real path to hand the OS (see
    // `drag.rs`), so only they pay for watching every pointer move over the
    // row. Not when files are missing: a drag carrying only part of them, or
    // nothing, would contradict the row.
    if missing == 0 && matches!(item.kind, Kind::Image | Kind::Files) {
        area.on_move(move |pos| Message::RowDragMoved(index, pos))
            .into()
    } else {
        area.into()
    }
}

// ---------------------------------------------------------------- preview

/// The selected entry in full. Everything here reads `state.preview`, built
/// when the selection changed: nothing is loaded, counted or cut per frame.
fn preview(state: &State, p: Palette) -> Element<'_, Message> {
    let Some(item) = state.visible.get(state.selected) else {
        return frame(Space::new(), p).into();
    };
    let content = match (&state.editing, &state.preview) {
        (Some(content), _) => editor(content, p),
        (None, preview) => shown(item, preview, state.locale(), p),
    };
    // Two frames: what the entry is, then the entry. In one, its first line read
    // as a third title under the source and the details.
    let body = column![content]
        .push(foot(state, item, p))
        .spacing(14)
        // Its first line sits level with the first row's.
        .padding(Padding::from([10, 16]));
    column![
        frame(heading(state, item, p), p)
            .center_y(t::HEADING_H)
            .padding(Padding {
                left: 12.0,
                right: 8.0,
                ..Padding::ZERO
            }),
        frame(body, p),
    ]
    .spacing(8)
    .into()
}

/// Where the entry comes from, and what can be done with it.
fn heading<'a>(state: &'a State, item: &'a ClipItem, p: Palette) -> Element<'a, Message> {
    let l = state.locale();
    let source = if item.source.is_empty() {
        l.tr("Source inconnue", "Unknown source").to_string()
    } else {
        capitalised(&item.source)
    };
    // The application's own icon when the platform could learn one, otherwise
    // its initial on a colour of its own.
    let mark: Element<'_, Message> = match state.icons.get(item.source.as_str()) {
        Some(handle) => image(handle.clone()).width(26.0).height(26.0).into(),
        None => {
            let ground = t::app_colour(&item.source);
            container(
                text(source.chars().next().unwrap_or('?').to_string())
                    .size(13.0)
                    .font(t::MEDIUM)
                    .color(iced::Color::WHITE),
            )
            .center(26.0)
            .style(move |_| filled(ground, 8.0))
            .into()
        }
    };
    let edit = (state.can_edit() || state.editing.is_some()).then(|| {
        icon_button(
            Glyph::Edit,
            if state.editing.is_some() {
                p.accent
            } else {
                p.faint
            },
            l.tr("Modifier", "Edit"),
            Message::ToggleEdit,
            p,
        )
    });
    let (pin, ink, says) = if item.pinned {
        (Glyph::Pinned, p.pin, l.tr("Détacher", "Unpin"))
    } else {
        (Glyph::Pin, p.faint, l.tr("Épingler", "Pin"))
    };
    let delete = l.tr("Supprimer", "Delete");
    let actions = row![]
        .push(edit)
        .push(icon_button(pin, ink, says, Message::TogglePin, p))
        .push(icon_button(
            Glyph::Delete,
            p.faint,
            delete,
            Message::Delete,
            p,
        ));
    let band = row![
        mark,
        text(source)
            .size(14.0)
            .font(t::MEDIUM)
            .color(p.bright)
            .wrapping(text::Wrapping::None),
        line(detail(state, item), 13.0, t::SANS, p.faint),
        actions,
    ]
    .spacing(10)
    .align_y(iced::Alignment::Center);
    mouse_area(band).on_press(Message::DragWindow).into()
}

/// "Rust, 5 lines, 2 min".
fn detail(state: &State, item: &ClipItem) -> String {
    let l = state.locale();
    let mut parts: Vec<String> = Vec::new();
    match &state.preview {
        Preview::Text {
            lang, chars, lines, ..
        } => {
            parts.extend(lang.map(|lang| lang.name().to_string()));
            if *lines > 1 {
                parts.push(format!(
                    "{} {}",
                    copycopy_core::grouped(*lines),
                    plural(l, *lines, ("ligne", "lignes"), ("line", "lines"))
                ));
            }
            // One measure is enough, and two do not fit beside the source.
            if lang.is_none() && *lines <= 1 {
                parts.push(format!(
                    "{} {}",
                    copycopy_core::grouped(*chars),
                    plural(
                        l,
                        *chars,
                        ("caractère", "caractères"),
                        ("character", "characters")
                    )
                ));
            }
        }
        Preview::Image {
            size: Some((w, h)), ..
        } => parts.push(format!("{w} × {h}")),
        Preview::Files(paths) => parts.push(format!(
            "{} {}",
            paths.len(),
            plural(l, paths.len(), ("fichier", "fichiers"), ("file", "files"))
        )),
        _ => {}
    }
    parts.push(age(item, l));
    parts.join(", ")
}

fn shown<'a>(
    item: &'a ClipItem,
    preview: &'a Preview,
    l: Locale,
    p: Palette,
) -> Element<'a, Message> {
    match preview {
        Preview::Text { body, .. } if item.kind == Kind::Url => {
            let bare = body.trim();
            let bare = bare.split_once("://").map_or(bare, |(_, rest)| rest);
            let (host, path) = bare.split_at(bare.find('/').unwrap_or(bare.len()));
            let wrapped = |says: &'a str, size: f32| {
                text(says)
                    .size(size)
                    .width(Length::Fill)
                    .wrapping(text::Wrapping::WordOrGlyph)
            };
            scrolled(
                column![wrapped(host, 15.0).font(t::MEDIUM).color(p.bright)]
                    .push((path.len() > 1).then(|| wrapped(path, 13.0).color(p.text)))
                    .spacing(3),
                p,
            )
        }
        Preview::Text {
            body,
            code,
            cut,
            links,
            tokens,
            masked,
            ..
        } => {
            // The list's own size: the panel shows more of the text, not a
            // bigger one.
            let (font, size, leading) = if *code {
                (t::MONO, 12.5, 1.6)
            } else {
                (t::SANS, 14.0, 1.5)
            };
            // `WordOrGlyph`, not the default `Word`: a URL with no spaces is a
            // single word, so plain word-wrapping never breaks it — it just
            // keeps growing past the panel instead.
            let content = rich_text(painted_spans(body, tokens, links, masked, p))
                .size(size)
                .line_height(text::LineHeight::Relative(leading))
                .font(font)
                .color(p.bright)
                .width(Length::Fill)
                .wrapping(text::Wrapping::WordOrGlyph)
                .on_link_click(Message::OpenLink);
            let rest = cut.then(|| {
                text(l.tr(
                    "La suite n'est pas affichée. Trop long pour être modifié ici.",
                    "The rest is not shown. Too long to edit here.",
                ))
                .size(13.0)
                .color(p.faint)
            });
            scrolled(column![content].push(rest).spacing(10), p)
        }
        // ScaleDown, never up: a small screenshot stays sharp at its real size
        // instead of being blown up into a blur.
        Preview::Image { handle, .. } => container(
            image(handle.clone())
                .content_fit(ContentFit::ScaleDown)
                .border_radius(8.0),
        )
        .center(Length::Fill)
        .into(),
        Preview::Files(paths) => scrolled(
            iced::widget::Column::with_children(
                paths.iter().map(|(path, exists)| file(path, *exists, l, p)),
            )
            .spacing(12),
            p,
        ),
        Preview::Unavailable(why) => container(text(why.as_str()).size(13.0).color(p.faint))
            .height(Length::Fill)
            .into(),
        Preview::Empty => Space::new().height(Length::Fill).into(),
    }
}

/// One copied file: its name, then the folder it is in.
fn file<'a>(path: &'a str, exists: bool, l: Locale, p: Palette) -> Element<'a, Message> {
    let at = std::path::Path::new(path);
    let name = (at.file_name()).map_or_else(|| path.into(), |n| n.to_string_lossy());
    let folder = (at.parent()).map_or_else(String::new, |d| d.display().to_string());
    let (ink, under) = if exists {
        (p.bright, folder)
    } else {
        let gone = l.tr("Introuvable", "Missing");
        (p.faint, format!("{gone}, {folder}"))
    };
    let kind = at.extension().unwrap_or_default().to_string_lossy();
    let color = t::alpha(t::app_colour(&kind), if exists { 1.0 } else { 0.4 });
    // Wrapped rather than cut: the end of a long name is its extension, and the
    // whole path has nowhere else to be read.
    let wrapped = |says: String, size: f32, ink| {
        text(says)
            .size(size)
            .color(ink)
            .width(Length::Fill)
            .wrapping(text::Wrapping::WordOrGlyph)
    };
    row![
        icon(Glyph::File, color),
        column![
            wrapped(name.into_owned(), 14.0, ink).font(t::MEDIUM),
            wrapped(under, 12.5, p.faint),
        ]
        .spacing(1),
    ]
    .spacing(13)
    .align_y(iced::Alignment::Center)
    .into()
}

fn scrolled<'a>(content: impl Into<Element<'a, Message>>, p: Palette) -> Element<'a, Message> {
    scrollable(container(content).padding(Padding {
        right: 10.0,
        ..Padding::ZERO
    }))
    .id(PREVIEW_ID)
    .height(Length::Fill)
    .direction(thin_scrollbar())
    .style(quiet_scroll(p))
    .into()
}

/// The line under the preview, when there is something to decide: an error, an
/// edit to finish, a value to mask or not, a link to open. Nothing otherwise.
fn foot<'a>(state: &'a State, item: &'a ClipItem, p: Palette) -> Option<Element<'a, Message>> {
    let l = state.locale();
    let space = || Space::new().width(Length::Fill);
    if let Some((says, at)) = &state.flash {
        if at.elapsed().as_secs_f32() < 3.0 {
            return Some(line(says.as_str(), 13.0, t::SANS, p.bright).into());
        }
    }
    if state.editing.is_some() {
        return Some(
            row![
                space(),
                link_button(l.tr("Annuler", "Cancel"), Message::ToggleEdit, p),
                link_button(
                    l.tr("Copier cette version", "Copy this version"),
                    Message::Activate,
                    p
                ),
            ]
            .spacing(4)
            .into(),
        );
    }
    let Preview::Text { found, .. } = &state.preview else {
        return None;
    };
    let (emails, secrets) = state.masks();
    // Something will be masked: the way round it, once. Above the
    // others: it comes and goes with them, and they must not move under the
    // pointer that has just clicked one.
    let as_is = (found.1 > 0 && secrets || found.0 > 0 && emails).then(|| {
        row![
            space(),
            link_button(
                l.tr("Copier en clair (Maj+Entrée)", "Copy as is (Shift+Enter)"),
                Message::ActivateAsIs,
                p
            ),
        ]
    });
    let mut lines = column![].spacing(2).push(as_is);
    for (n, on, word, flip) in [
        (
            found.1,
            secrets,
            plural(l, found.1, ("secret", "secrets"), ("secret", "secrets")),
            Message::SetHideSecrets(!secrets),
        ),
        (
            found.0,
            emails,
            plural(l, found.0, ("e-mail", "e-mails"), ("email", "emails")),
            Message::SetHideEmails(!emails),
        ),
    ] {
        if n == 0 {
            continue;
        }
        let how = match (on, l, n > 1) {
            (true, Locale::Fr, false) => "masqué au collage",
            (true, Locale::Fr, true) => "masqués au collage",
            (false, Locale::Fr, false) => "collé en clair",
            (false, Locale::Fr, true) => "collés en clair",
            (true, Locale::En, _) => "masked on paste",
            (false, Locale::En, _) => "pasted as is",
        };
        let says = if on {
            l.tr("Montrer", "Show")
        } else {
            l.tr("Masquer", "Mask")
        };
        lines = lines.push(
            row![
                text(format!("{n} {word} {how}")).size(13.0).color(p.faint),
                space(),
                // The colour of what it masks, in the text above.
                link_button_in(p.accent, says, flip, p),
            ]
            .align_y(iced::Alignment::Center),
        );
    }
    let open = match &item.payload {
        copycopy_core::Payload::Text(address)
            if item.kind == Kind::Url && copycopy_core::links::is_openable(address.trim()) =>
        {
            Some(row![
                space(),
                link_button(
                    l.tr("Ouvrir le lien", "Open the link"),
                    Message::OpenLink(address.trim().to_string()),
                    p
                ),
            ])
        }
        _ => None,
    };
    (*found != (0, 0) || open.is_some()).then(|| lines.push(open).into())
}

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
    links: &[(std::ops::Range<usize>, String)],
    masked: &[std::ops::Range<usize>],
    p: Palette,
) -> Vec<iced::advanced::text::Span<'a, String, Font>> {
    let mut cuts: Vec<usize> =
        Vec::with_capacity((tokens.len() + links.len() + masked.len()) * 2 + 2);
    cuts.push(0);
    cuts.push(body.len());
    for range in tokens
        .iter()
        .map(|(r, _)| r)
        .chain(links.iter().map(|(r, _)| r))
        .chain(masked)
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
        // A placeholder takes the accent over everything: it is the one part of
        // the text that is not the original. Inside a link it stays clickable.
        let placeholder = masked.iter().any(|r| r.start <= start && end <= r.end);
        let piece = if let Some((_, address)) =
            (links.iter()).find(|(l, _)| l.start <= start && end <= l.end)
        {
            let piece = span(piece).link(address.clone()).underline(true);
            if placeholder {
                piece.color(p.accent)
            } else {
                piece
            }
        } else if placeholder {
            span(piece).color(p.accent)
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
        spans.push(piece);
    }
    spans
}

/// Which of the palette's colours each kind takes: three are enough to read
/// code by, and more would be the loudest thing in the window.
fn ink(token: Token, p: Palette) -> iced::Color {
    match token {
        Token::Comment => p.faint,
        Token::Str => p.string,
        Token::Number | Token::Key => p.number,
        Token::Keyword | Token::Tag => p.keyword,
    }
}

fn capitalised(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// The word for `n` of something, in the interface's language: French takes
/// the singular up to one, English only at exactly one — "0 items".
pub fn plural<'a>(l: Locale, n: usize, fr: (&'a str, &'a str), en: (&'a str, &'a str)) -> &'a str {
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

/// The selected text, editable. Uncoloured: our highlighter works on the whole
/// text, iced's editor line by line, and no adapter exists yet.
fn editor(content: &text_editor::Content, p: Palette) -> Element<'_, Message> {
    use iced::keyboard::{key::Named, Key};
    text_editor(content)
        .id(crate::EDITOR_ID)
        .on_action(Message::EditAction)
        .font(t::MONO)
        .size(12.5)
        .line_height(text::LineHeight::Relative(1.6))
        .height(Length::Fill)
        .padding(0)
        .wrapping(text::Wrapping::WordOrGlyph)
        // Plain Enter breaks the line, as in any editor; ⌘↩ / Ctrl+Enter copies.
        .key_binding(|press| {
            if press.key == Key::Named(Named::Enter) && press.modifiers.command() {
                Some(text_editor::Binding::Custom(Message::Activate))
            } else {
                text_editor::Binding::from_key_press(press)
            }
        })
        .style(move |_, _| text_editor::Style {
            background: Background::Color(p.panel),
            border: Border::default(),
            placeholder: p.faint,
            value: p.bright,
            selection: t::alpha(p.accent, 0.3),
        })
        .into()
}

/// Thin, over the content rather than beside it, and only there while the
/// pointer is: see `quiet_scroll`.
pub fn thin_scrollbar() -> scrollable::Direction {
    scrollable::Direction::Vertical(
        scrollable::Scrollbar::new()
            .width(4)
            .scroller_width(4)
            .margin(2),
    )
}

pub fn quiet_scroll(p: Palette) -> impl Fn(&Theme, scrollable::Status) -> scrollable::Style {
    move |theme, status| {
        let strength = match status {
            scrollable::Status::Active { .. } => 0.0,
            scrollable::Status::Hovered { .. } => 0.2,
            scrollable::Status::Dragged { .. } => 0.4,
        };
        scrollable::Style {
            vertical_rail: scrollable::Rail {
                background: None,
                border: Border::default(),
                scroller: scrollable::Scroller {
                    background: Background::Color(t::alpha(p.text, strength)),
                    border: Border::default().rounded(2),
                },
            },
            ..scrollable::default(theme, status)
        }
    }
}
