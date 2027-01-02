//! The settings, in the preview's place. Four short sections rather than one
//! long page: each fits the panel whole.

use iced::widget::{button, canvas, column, container, row, scrollable, text, toggler, Space};
use iced::{Alignment, Background, Border, Element, Length, Padding};

use crate::glyph::LogoMark;
use crate::locale::Locale;
use crate::theme::{self as t, Mode, Palette};
use crate::view::{filled, quiet_scroll, tab, thin_scrollbar};
use crate::{Message, Purge, State};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    Look,
    Behaviour,
    History,
    About,
}

impl Section {
    /// From `--settings`, to open on one of them for a screenshot.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "look" => Some(Self::Look),
            "behaviour" => Some(Self::Behaviour),
            "history" => Some(Self::History),
            "about" => Some(Self::About),
            _ => None,
        }
    }
}

pub fn view(state: &State, p: Palette) -> Element<'_, Message> {
    let l = state.locale();
    let mut sections = row![].spacing(2);
    for (name, section) in [
        (l.tr("Apparence", "Look"), Section::Look),
        (l.tr("Comportement", "Behaviour"), Section::Behaviour),
        (l.tr("Historique", "History"), Section::History),
        (l.tr("À propos", "About"), Section::About),
    ] {
        sections = sections.push(
            tab(
                text(name).size(13.0),
                state.section == section,
                false,
                Message::SetSection(section),
                p,
            )
            .padding(Padding::from([5, 10])),
        );
    }
    let content = match state.section {
        Section::Look => look(state, p),
        Section::Behaviour => behaviour(state, p),
        Section::History => history(state, p),
        Section::About => about(state, p),
    };
    // An error shows here too: a switch the system refused says why.
    let error = (state.flash.as_ref())
        .filter(|(_, at)| at.elapsed().as_secs_f32() < 3.0)
        .map(|(says, _)| note(says.as_str(), p).color(p.bright));
    // Scrolls rather than squeezes, for a long path or a long reason.
    column![
        sections,
        scrollable(container(content).padding(Padding::from([0, 10])))
            .height(Length::Fill)
            .direction(thin_scrollbar())
            .style(quiet_scroll(p)),
    ]
    .push(error.map(|e| container(e).padding(Padding::from([0, 10]))))
    .spacing(14)
    .padding(Padding {
        top: 11.0,
        right: 8.0,
        bottom: 12.0,
        left: 8.0,
    })
    .into()
}

// ------------------------------------------------------------------ parts

fn title<'a>(says: &'a str, p: Palette) -> iced::widget::Text<'a> {
    text(says).size(14.0).font(t::MEDIUM).color(p.bright)
}

/// `WordOrGlyph`: a path has no spaces to break at, and would run past the
/// panel instead of onto a second line.
fn note<'a>(says: impl text::IntoFragment<'a>, p: Palette) -> iced::widget::Text<'a> {
    text(says)
        .size(13.0)
        .color(p.faint)
        .width(Length::Fill)
        .wrapping(text::Wrapping::WordOrGlyph)
}

/// One setting: what it does, and its control on the right when it has one.
fn setting<'a>(
    name: &'a str,
    says: impl text::IntoFragment<'a>,
    control: Option<Element<'a, Message>>,
    p: Palette,
) -> Element<'a, Message> {
    container(
        row![column![text(name).size(14.0).color(p.bright), note(says, p)].spacing(1)]
            .push(control)
            .spacing(20)
            .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([9, 0]))
    .into()
}

fn switch<'a>(on: bool, flip: fn(bool) -> Message, p: Palette) -> Element<'a, Message> {
    toggler(on)
        .on_toggle(flip)
        .size(20)
        .style(move |_, _| toggler::Style {
            background: Background::Color(if on { p.accent } else { p.faint }),
            background_border_width: 0.0,
            background_border_color: p.accent,
            foreground: Background::Color(p.card),
            foreground_border_width: 0.0,
            foreground_border_color: p.card,
            text_color: None,
            border_radius: None,
            padding_ratio: 0.1,
        })
        .into()
}

fn pill<'a>(
    says: impl text::IntoFragment<'a>,
    strong: bool,
    on_press: Option<Message>,
    p: Palette,
) -> Element<'a, Message> {
    button(text(says).size(13.0))
        .padding(Padding::from([7, 13]))
        .on_press_maybe(on_press)
        .style(move |_, status| {
            let (ground, ink) = match status {
                _ if strong => (p.accent, p.card),
                button::Status::Disabled => (t::alpha(p.selected, 0.5), p.faint),
                button::Status::Hovered | button::Status::Pressed => {
                    (t::alpha(p.faint, 0.3), p.bright)
                }
                button::Status::Active => (p.selected, p.bright),
            };
            button::Style {
                background: Some(Background::Color(ground)),
                text_color: ink,
                border: Border::default().rounded(10.0),
                ..Default::default()
            }
        })
        .into()
}

/// A key, as the shortcuts are written.
fn key<'a>(says: &'a str, p: Palette) -> Element<'a, Message> {
    container(text(says).size(13.0).color(p.bright))
        .padding(Padding::from([3, 9]))
        .style(move |_| filled(p.selected, 7.0))
        .into()
}

// --------------------------------------------------------------- sections

fn look(state: &State, p: Palette) -> Element<'_, Message> {
    let l = state.locale();
    let themes = [
        [
            (l.tr("Sombre", "Dark"), Mode::Dark),
            ("Minuit", Mode::Minuit),
            (l.tr("Clinique sombre", "Clinique dark"), Mode::CliniqueDark),
        ],
        [
            (l.tr("Clair", "Light"), Mode::Light),
            ("Lavande", Mode::Lavande),
            (
                l.tr("Clinique clair", "Clinique light"),
                Mode::CliniqueLight,
            ),
        ],
    ];
    let grid = column(themes.map(|line| {
        row(line.map(|(name, mode)| thumbnail(name, mode, state.theme_mode() == mode, p)))
            .spacing(8)
            .into()
    }))
    .spacing(6);
    // Each language named in itself: whoever cannot read the current one
    // still finds their own.
    let language = |name, to| {
        tab(
            text(name).size(13.0),
            l == to,
            false,
            Message::SetLocale(to),
            p,
        )
    };
    column![
        title(l.tr("Thème", "Theme"), p),
        Space::new().height(6.0),
        grid,
        Space::new().height(14.0),
        row![
            text(l.tr("Langue", "Language")).size(14.0).color(p.bright),
            Space::new().width(Length::Fill),
            language("Français", Locale::Fr),
            language("English", Locale::En),
        ]
        .spacing(2)
        .align_y(Alignment::Center),
    ]
    .into()
}

/// A theme as the window in small, in its own colours.
fn thumbnail(name: &str, mode: Mode, on: bool, p: Palette) -> Element<'_, Message> {
    let own = mode.palette();
    let bar = |width: f32, height: f32, color| {
        container(Space::new())
            .width(width)
            .height(height)
            .style(move |_| filled(color, height.min(8.0) / 2.0))
    };
    let menu = column![
        container(Space::new())
            .width(Length::Fill)
            .height(12.0)
            .style(move |_| filled(own.selected, 4.0)),
        container(bar(32.0, 4.0, own.faint)).padding(Padding::from([0, 4])),
        container(bar(24.0, 4.0, own.faint)).padding(Padding::from([0, 4])),
    ]
    .spacing(5)
    .width(Length::FillPortion(5));
    let panel = container(bar(22.0, 4.0, own.accent))
        .padding(Padding::from([8, 7]))
        .width(Length::FillPortion(6))
        .height(Length::Fill)
        .style(move |_| filled(own.panel, 5.0));
    let picture = container(row![menu, panel].spacing(5))
        .padding(6)
        .width(Length::Fill)
        .height(52.0)
        .style(move |_| iced::widget::container::Style {
            border: Border {
                color: p.rim,
                width: 1.0,
                radius: 8.0.into(),
            },
            ..filled(own.card, 8.0)
        });
    button(
        column![
            picture,
            text(name).size(12.5).wrapping(text::Wrapping::None),
        ]
        .spacing(6),
    )
    .padding(6)
    .width(Length::FillPortion(1))
    .on_press(Message::SetTheme(mode))
    .style(move |_, status| {
        let over = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: (on || over).then_some(Background::Color(p.selected)),
            text_color: if on { p.bright } else { p.text },
            border: Border::default().rounded(12.0),
            ..Default::default()
        }
    })
    .into()
}

fn behaviour(state: &State, p: Palette) -> Element<'_, Message> {
    use copycopy_platform::paste::Unavailable;
    let l = state.locale();
    // A switch only where it can work. Elsewhere the reason shows instead of a
    // control that would do nothing.
    let paste = l.tr("Coller automatiquement", "Paste automatically");
    let paste = match copycopy_platform::paste::availability() {
        Ok(()) => setting(
            paste,
            l.tr(
                "Dans l'application d'où vous venez",
                "Into the application you came from",
            ),
            Some(switch(state.auto_paste(), Message::SetAutoPaste, p)),
            p,
        ),
        Err(why) => setting(
            paste,
            match why {
                Unavailable::Wayland => {
                    l.tr("Indisponible sous Wayland", "Not available under Wayland")
                }
                Unavailable::NoXServer => l.tr("Aucun serveur X", "No X server"),
                Unavailable::Unsupported => l.tr(
                    "Pas encore disponible sur ce système",
                    "Not available on this system yet",
                ),
            },
            None,
            p,
        ),
    };
    let startup = l.tr("Ouvrir avec la session", "Start with the session");
    let startup = match crate::autostart::availability(l) {
        Ok(()) => setting(
            startup,
            l.tr(
                "copycopy attend en fond, sans fenêtre",
                "copycopy waits in the background, with no window",
            ),
            Some(switch(state.autostart(), Message::SetAutostart, p)),
            p,
        ),
        Err(reason) => setting(startup, reason, None, p),
    };
    let (emails, secrets) = state.masks();
    column![
        paste,
        startup,
        setting(
            l.tr("Masquer les e-mails", "Mask emails"),
            l.tr(
                "Collés en [email-1], [email-2]…",
                "Pasted as [email-1], [email-2]…"
            ),
            Some(switch(emails, Message::SetHideEmails, p)),
            p,
        ),
        setting(
            l.tr("Masquer les secrets", "Mask secrets"),
            l.tr(
                "Clés, jetons et mots de passe",
                "Keys, tokens and passwords",
            ),
            Some(switch(secrets, Message::SetHideSecrets, p)),
            p,
        ),
        setting(
            l.tr(
                "Masquer aussi hors de copycopy",
                "Mask outside copycopy too"
            ),
            l.tr(
                "Chaque copie, dans toutes les apps",
                "Every copy, in every application",
            ),
            Some(switch(state.hide_copies(), Message::SetHideCopies, p)),
            p,
        ),
        setting(
            l.tr("Raccourci", "Shortcut"),
            l.tr("Modifiable dans copycopy.conf", "Set in copycopy.conf"),
            Some(key(state.hotkey(), p)),
            p,
        ),
    ]
    .into()
}

fn history(state: &State, p: Palette) -> Element<'_, Message> {
    let l = state.locale();
    // The tabs' names and order, so a cleanup reads as the tab it empties.
    // Armed, a pill turns accent and asks; the second press deletes.
    let purge = |name: &'static str, count: usize, purge: Purge| {
        let armed = state.purge_armed == Some(purge);
        let says = if armed {
            l.tr("Confirmer ?", "Confirm?").to_string()
        } else {
            format!("{name} {}", copycopy_core::grouped(count))
        };
        pill(says, armed, (count > 0).then_some(Message::Purge(purge)), p)
    };
    let mut pills = row![].spacing(8);
    for (fr, en, kind) in crate::FILTERS {
        let count = kind.map_or(state.purgeable.all, |k| state.purgeable.of(k));
        pills = pills.push(purge(l.tr(fr, en), count, Purge::Kind(kind)));
    }
    pills = pills.push(purge(
        l.tr("Introuvables", "Missing"),
        state.gone,
        Purge::Gone,
    ));
    let place = state.data_dir.as_ref().map_or_else(
        || l.tr("Introuvable", "Not found").to_string(),
        |d| d.display().to_string(),
    );
    column![
        title(l.tr("Supprimer des entrées", "Delete entries"), p),
        note(
            l.tr(
                "Les entrées épinglées sont toujours gardées.",
                "Pinned entries are always kept.",
            ),
            p
        ),
        Space::new().height(10.0),
        pills.wrap().vertical_spacing(8),
        Space::new().height(26.0),
        title(l.tr("Emplacement des données", "Where the data is"), p),
        note(place, p),
    ]
    .spacing(2)
    .into()
}

fn about(state: &State, p: Palette) -> Element<'_, Message> {
    let l = state.locale();
    let identity = row![
        canvas(LogoMark { rim: p.rim }).width(24.0).height(24.0),
        title("copycopy", p),
        text(concat!(env!("CARGO_PKG_VERSION"), ", MIT"))
            .size(13.0)
            .color(p.faint),
        Space::new().width(Length::Fill),
        pill(
            l.tr("Quitter copycopy", "Quit copycopy"),
            false,
            Some(Message::Quit),
            p
        ),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    let release = state.update.as_ref().map(|version| {
        let says = if state.updating {
            format!("{} {version}…", l.tr("Téléchargement de", "Downloading"))
        } else {
            format!(
                "copycopy {version} {}",
                l.tr("est disponible", "is available")
            )
        };
        let install = (!state.updating).then(|| {
            pill(
                if crate::update::installable() {
                    l.tr("Installer", "Install")
                } else {
                    l.tr("Voir la version", "See the release")
                },
                false,
                Some(Message::InstallUpdate),
                p,
            )
        });
        row![text(says).size(14.0).color(p.bright).width(Length::Fill)]
            .push(install)
            .align_y(Alignment::Center)
    });

    let (edit, pin) = if cfg!(target_os = "macos") {
        ("⌘ E", "ctrl B")
    } else {
        ("ctrl E", "ctrl B")
    };
    let shortcut = |does: &'static str, keys: &'static str| {
        row![
            text(does).size(14.0).color(p.text).width(Length::Fill),
            key(keys, p)
        ]
        .align_y(Alignment::Center)
    };
    let pair = |a, b| row![a, b].spacing(32);
    column![
        identity,
        Space::new().height(4.0),
        setting(
            l.tr("Chercher les mises à jour", "Check for updates"),
            l.tr("Une fois par jour, sur GitHub", "Once a day, on GitHub"),
            Some(switch(
                state.config.check_updates,
                Message::SetCheckUpdates,
                p
            )),
            p,
        ),
    ]
    .push(release)
    .push(Space::new().height(12.0))
    .push(title(l.tr("Touches", "Keys"), p))
    .push(Space::new().height(8.0))
    .push(
        column![
            pair(
                shortcut(l.tr("Copier", "Copy"), "enter"),
                shortcut(l.tr("Modifier", "Edit"), edit)
            ),
            pair(
                shortcut(l.tr("Épingler", "Pin"), pin),
                shortcut(l.tr("Supprimer", "Delete"), l.tr("suppr", "del"))
            ),
            pair(
                shortcut(l.tr("Filtrer", "Filter"), "ctrl 1-6"),
                shortcut(l.tr("Fermer", "Close"), "esc")
            ),
        ]
        .spacing(8),
    )
    .into()
}
