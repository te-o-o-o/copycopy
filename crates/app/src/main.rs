//! copycopy — a clipboard manager.
//!
//! It is a **resident process**: it captures continuously and only opens its
//! window on demand, through the global shortcut or `--show` from a second
//! process. Without that it would only remember what you copy while you are
//! looking at it.
//!
//!   copycopy                  # start the resident, window closed
//!   copycopy --open           # start and open the window
//!   copycopy --show           # ask the resident to open
//!   copycopy --quit           # stop the resident
//!   copycopy --headless       # console capture, no interface (debug)
//!   copycopy --demo           # multilingual sample data
//!   copycopy --backend wayland|x11|poll
//!   copycopy --screenshot out.png --for 10
//!   copycopy --scroll 400      # open scrolled, to check virtualisation
//!   copycopy --settings [look|behaviour|history|about]   # open on the settings
//!   copycopy --filter code     # open with a type filter, to check the band
//!
//! Ctrl+Q (Cmd+Q on macOS) in the window stops the resident, like `--quit`.

// No console window on Windows: a resident has no business owning one, and
// closing it used to stop capture without a word. See `console`.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod autostart;
mod config;
mod console;
mod drag;
mod fonts;
mod glyph;
mod hotkey;
mod icon;
mod ipc;
mod line;
mod locale;
mod mark;
mod settings;
mod theme;
mod update;
mod view;

use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use copycopy_core::{store::Store, ClipEvent, ClipItem, History, Kind, Payload};
use copycopy_platform::{BackendKind, Capture, Setter};
use iced::widget::scrollable;
use iced::Animation;
use iced::{keyboard, window, Subscription, Task, Theme};

use config::Config;

const CAPACITY: usize = 1000;
const SEARCH_ID: &str = "search";
const SCROLL_ID: &str = "clips";
const PREVIEW_ID: &str = "preview";
pub(crate) const EDITOR_ID: &str = "editor";
/// Eight rows, and the preview beside them. The settings fit in it too.
const WINDOW_SIZE: (f32, f32) = (860.0, 440.0);
/// It can be made larger, or shorter down to five rows. Not narrower: the
/// settings' sections would no longer fit on their line.
const MIN_SIZE: (f32, f32) = (860.0, 320.0);
/// Rows that carry a number, and the keys that copy them.
pub const NUMBERED: usize = 6;
/// Past this, the panel stops at a notice. A text widget lays out everything it
/// is given, and a clipboard can hold megabytes: previewing a whole log file
/// would stall every resize.
const PREVIEW_CHARS: usize = 10_000;
/// A compositor may report a focus loss right after opening; without this
/// grace period the window would close again immediately.
const FOCUS_GRACE: Duration = Duration::from_millis(600);
/// How long a deletion can be undone.
const UNDO: Duration = Duration::from_secs(6);
/// How long quitting waits for the event loop to stop on its own before the
/// process is ended regardless. See `State::quit`.
const QUIT_GRACE: Duration = Duration::from_millis(1500);
/// Between handing the focus back and pressing Ctrl+V for the user: long
/// enough for the previous application to be active again, short enough to
/// feel like the entry landed straight away.
const PASTE_DELAY: Duration = Duration::from_millis(150);
/// Fade-out of the row the selection just left. The new row lights at once.
const SELECT_FADE: Duration = Duration::from_millis(110);

static BOOT: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
/// Wake-ups from the global shortcut and from the IPC. Parked here because
/// `Subscription::run` only takes a function pointer, with no captures.
static WAKE: Mutex<Option<std::sync::mpsc::Receiver<Wake>>> = Mutex::new(None);

#[derive(Debug, Clone)]
pub enum Wake {
    Hotkey,
    Command(String),
    /// A row dragged out of the window was dropped somewhere else. Only macOS
    /// sends it: its drag session ends after `drag::start` has returned.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Dropped,
}

/// The sending end of `WAKE`, for wake-ups that start somewhere with no channel
/// of their own — a callback AppKit runs after the drag has ended.
static WAKER: std::sync::OnceLock<std::sync::mpsc::Sender<Wake>> = std::sync::OnceLock::new();

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn wake(wake: Wake) {
    if let Some(tx) = WAKER.get() {
        let _ = tx.send(wake);
    }
}

// ------------------------------------------------------------------ state

pub struct State {
    pub history: History,
    /// What the list shows, materialised. Below three characters it is the
    /// in-memory window filtered; at three or more it is the answer of a
    /// trigram query over the whole database — which is what lets the history
    /// outgrow memory. Rebuilt only on a query change or a capture, never in
    /// `view()`.
    pub visible: Vec<ClipItem>,
    pub query: String,
    /// What the detail panel shows for the selected entry.
    pub preview: Preview,
    /// Content hash of the entry `preview` was built for, so it is rebuilt only
    /// when the selection really lands on another entry — not on every arrow
    /// press that ends where it started, nor on a refilter that kept it.
    pub preview_key: Option<u64>,
    /// The right-hand panel shows the settings instead of the preview.
    pub settings_open: bool,
    pub section: settings::Section,
    /// Only entries of this type are listed; `None` lists them all.
    pub kind_filter: Option<Kind>,
    /// Per-type counts for the filter pills, worked out in `refilter`.
    pub counts: FilterCounts,
    /// What the search matched in each listed title, as byte ranges, parallel
    /// to `visible`; empty without a query. Worked out in `refilter`.
    pub hits: Vec<Vec<std::ops::Range<usize>>>,
    /// What each cleanup in the settings would remove: the unpinned entries
    /// of the whole history, whatever the search. Worked out in `refilter`.
    pub purgeable: FilterCounts,
    /// Unpinned file entries none of whose files exist any more.
    pub gone: usize,
    /// The cleanup pressed once, waiting for the second press that confirms
    /// it. Nothing is undone here, so nothing is deleted on a single click.
    pub purge_armed: Option<Purge>,
    /// Where configuration, database, images and log live. Found once at boot:
    /// finding it checks the disk for a portable configuration, which has no
    /// place in a frame.
    pub data_dir: Option<std::path::PathBuf>,
    /// One icon per source application, never one per entry — at a hundred
    /// thousand entries coming from a dozen applications, the difference is
    /// the design. Keyed by the source name the entry carries, filled as
    /// captures arrive and kept on disk beside the database so a restart does
    /// not start blind.
    pub icons: std::collections::HashMap<String, iced::widget::image::Handle>,
    /// How many of a file entry's paths no longer exist, keyed by the entry's
    /// hash; absent means all are there. Filled by `refilter` for the file
    /// entries it has not checked yet, and emptied each time the window opens,
    /// so a file is looked up once per opening — never in `view()`, and not
    /// again on every keystroke of a search.
    pub missing: std::collections::HashMap<u64, usize>,
    pub selected: usize,
    /// The row the selection just left, and its highlight fading from 1 to 0.
    /// Animating the selected index instead made the highlight sweep across
    /// every row in between, which read as a slide.
    pub left: usize,
    pub fade_out: Animation<f32>,
    pub hovered: Option<usize>,
    pub scroll_y: f32,
    pub viewport_h: f32,
    pub flash: Option<(String, Instant)>,
    /// The entry deleted last, still in the database until `UNDO` has passed or
    /// the window closes: undoing only has to forget this.
    pub doomed: Option<Doomed>,
    /// The entry that was just copied, moved back to the top once the window
    /// has closed.
    copied: Option<Copied>,
    setter: Setter,
    /// What the numbered placeholders stand for.
    vault: copycopy_core::mask::Vault,
    /// The text on the clipboard, when it holds placeholders copycopy knows.
    answer: Option<Answer>,
    /// The application in front when the window opened: where a copy is going.
    target: Option<String>,
    /// Absent when the database could not be opened: the application keeps
    /// working in memory rather than refusing to start.
    store: Option<Store>,
    config: Config,
    /// The window is created **once**, on the first open, then shown and
    /// hidden rather than destroyed: a palette has to appear instantly, and
    /// recreating a surface on every shortcut press is not free.
    window: Option<window::Id>,
    window_shown: bool,
    /// Set while a press on a row might turn into a drag-out; see [`Press`].
    press: Option<Press>,
    opened_at: Option<Instant>,
    close_on_blur: bool,
    /// The selected entry's text while it is being edited in the panel; `None`
    /// when the panel only reads. Dropped on Esc, on another selection and on
    /// the next open: the original entry is never changed.
    pub editing: Option<iced::widget::text_editor::Content>,
    /// A newer release, once a check found one.
    pub update: Option<String>,
    /// Set while that release downloads and is checked, before the swap.
    pub updating: bool,
    /// An edited text that was copied, with its source, stored as a new entry
    /// once the window is gone (`bump_copied`) so it lands above the original.
    edited: Option<(String, String)>,
    shot_path: Option<std::path::PathBuf>,
    shot_after: Duration,
    shot_done: bool,
    /// Kept alive: dropping it would unregister the global shortcut.
    _hotkeys: hotkey::Hotkeys,
}

/// The type filters, in the order of their pills and of Ctrl+1 to Ctrl+6:
/// French name, English name, type.
pub const FILTERS: [(&str, &str, Option<Kind>); 6] = [
    ("Tout", "All", None),
    ("Texte", "Text", Some(Kind::Text)),
    ("Code", "Code", Some(Kind::Code)),
    ("Liens", "Links", Some(Kind::Url)),
    ("Images", "Images", Some(Kind::Image)),
    ("Fichiers", "Files", Some(Kind::Files)),
];

/// A cleanup offered in the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purge {
    /// Every unpinned entry, or those of one type.
    Kind(Option<Kind>),
    /// File entries whose files are all gone.
    Gone,
}

/// How many entries each type filter would show for the current search.
#[derive(Debug, Clone, Copy, Default)]
pub struct FilterCounts {
    pub all: usize,
    text: usize,
    url: usize,
    code: usize,
    image: usize,
    files: usize,
}

impl FilterCounts {
    fn of_items<'a>(items: impl IntoIterator<Item = &'a ClipItem>) -> Self {
        let mut counts = Self::default();
        for item in items {
            counts.all += 1;
            match item.kind {
                Kind::Text => counts.text += 1,
                Kind::Url => counts.url += 1,
                Kind::Code => counts.code += 1,
                Kind::Image => counts.image += 1,
                Kind::Files => counts.files += 1,
            }
        }
        counts
    }

    pub fn of(&self, kind: Kind) -> usize {
        match kind {
            Kind::Text => self.text,
            Kind::Url => self.url,
            Kind::Code => self.code,
            Kind::Image => self.image,
            Kind::Files => self.files,
        }
    }
}

/// An entry on its way out; see `State::doomed`.
#[derive(Debug, Clone, Copy)]
pub struct Doomed {
    hash: u64,
    at: Instant,
}

/// The entry that went to the clipboard.
///
/// The hash rides along because the two things done with it need different
/// keys: the in-memory list is addressed by id, its database row by content
/// hash. Looking the hash up later would not work — a search result carries
/// the row id, which matches nothing in the loaded window.
#[derive(Debug, Clone, Copy)]
struct Copied {
    id: u64,
    hash: u64,
}

/// Applications that send what is pasted to an AI. An answer going from one to
/// another must not take the real values along. Editors are left out: that is
/// where the values are wanted. In a browser, no page can be told from another.
const AI_APPS: &[&str] = &[
    "chatgpt",
    "claude",
    "perplexity",
    "copilot",
    "gemini",
    "le chat",
    "grok",
    "deepseek",
    "lm studio",
    "ollama",
];

/// A text holding known placeholders, which carries their values everywhere but
/// in the application it came from: pasted back there, it would hand the AI
/// what was hidden from it.
struct Answer {
    hidden: String,
    restored: String,
    /// Where it came from, by every name the system gave it.
    from: Vec<String>,
    /// Which of the two the clipboard holds.
    shown: bool,
    at: Instant,
}

impl Answer {
    /// Whether the real values may be pasted into `front`. Not when it is
    /// unknown: the doubt goes to hiding.
    fn may_show(from: &[String], front: Option<&str>) -> bool {
        front.is_some_and(|front| {
            !from.iter().any(|f| f.eq_ignore_ascii_case(front))
                && !AI_APPS.iter().any(|ai| front.eq_ignore_ascii_case(ai))
        })
    }
}

/// A press on a row. On an image or a file entry it might be the start of a
/// drag-out, resolved on the next few moves.
///
/// `origin` starts empty: `mouse_area`'s `on_press` carries no position, so
/// the first move sample after the press is taken as the baseline instead of
/// the press point itself — close enough, since a press and its first move
/// land a frame apart at most.
#[derive(Debug, Clone, Copy)]
struct Press {
    index: usize,
    origin: Option<iced::Point>,
}

/// The detail panel's content, ready to draw.
pub enum Preview {
    Empty,
    Text {
        /// At most `PREVIEW_CHARS` characters of the entry, masked as the paste
        /// will be: what shows is what lands.
        body: String,
        code: bool,
        /// The language the detector recognised, when it was sure of one.
        lang: Option<copycopy_core::lang::Lang>,
        /// The web links inside `body`, and the address each one opens: the
        /// original, which a masked password would otherwise have broken.
        links: Vec<(std::ops::Range<usize>, String)>,
        /// What to colour, and as what — empty when no language was
        /// recognised. Scanned here for the same reason as `links`: once per
        /// selection, never per frame.
        tokens: Vec<(std::ops::Range<usize>, copycopy_core::highlight::Token)>,
        /// The placeholders inside `body`.
        masked: Vec<std::ops::Range<usize>>,
        /// Emails and secrets in the whole entry, masked or not, for the footer.
        found: (usize, usize),
        /// Counted once, on the whole entry, when the preview is built.
        chars: usize,
        lines: usize,
        cut: bool,
    },
    Image {
        /// Holds the PNG bytes; iced decodes them on its side and caches the
        /// result, so drawing it again costs nothing.
        handle: iced::widget::image::Handle,
        size: Option<(u32, u32)>,
    },
    /// Each path, and whether it still exists.
    Files(Vec<(String, bool)>),
    /// The entry exists but its content could not be read — an image whose
    /// file has gone, typically.
    Unavailable(String),
}

impl Preview {
    fn of(item: &ClipItem, l: locale::Locale, masks: (bool, bool)) -> Self {
        match &item.payload {
            Payload::Text(text) => {
                let chars = text.chars().count();
                // Bounded to the opening of the text, so this costs the same on
                // a line as on a megabyte of log.
                let lang = copycopy_core::lang::detect_from(text, &item.source);
                let body = match text.char_indices().nth(PREVIEW_CHARS) {
                    Some((end, _)) => text[..end].to_string(),
                    None => text.clone(),
                };
                let (body, masked, links) = masked_body(&body, masks);
                // The whole text: what the footer announces is what the paste
                // will do, not what the first 10,000 characters hold.
                let all = copycopy_core::mask::find(text, true, true);
                let secrets = all
                    .iter()
                    .filter(|(_, k)| *k == copycopy_core::mask::Found::Secret)
                    .count();
                let found = (all.len() - secrets, secrets);
                let tokens = match lang {
                    Some(lang) => copycopy_core::highlight::spans(&body, lang),
                    None => Vec::new(),
                };
                Preview::Text {
                    body,
                    masked,
                    found,
                    links,
                    tokens,
                    code: lang.is_some() || item.kind == copycopy_core::Kind::Code,
                    lang,
                    chars,
                    lines: text.lines().count().max(1),
                    cut: chars > PREVIEW_CHARS,
                }
            }
            Payload::Image { data, size } => match data.load() {
                Ok(bytes) => Preview::Image {
                    handle: iced::widget::image::Handle::from_bytes(bytes),
                    size: *size,
                },
                Err(e) => Preview::Unavailable(format!(
                    "{}{e}",
                    l.tr("image illisible : ", "unreadable image: ")
                )),
            },
            // One picture copied from a file manager — the everyday way to copy
            // an image on macOS — is shown as the picture, not as its path.
            Payload::Files(paths) => match paths.as_slice() {
                // Listed like any missing file, so it gets the same rim.
                [path] if !path.exists() => {
                    Preview::Files(vec![(path.display().to_string(), false)])
                }
                [path] if is_picture(path) => Preview::Image {
                    handle: iced::widget::image::Handle::from_path(path),
                    size: image::image_dimensions(path).ok(),
                },
                _ => Preview::Files(
                    paths
                        .iter()
                        .map(|p| (p.display().to_string(), p.exists()))
                        .collect(),
                ),
            },
        }
    }
}

/// A text as the paste will give it, where its placeholders are, and its links:
/// found in the original, so each keeps its real address, then moved to where
/// they stand once masked.
#[allow(clippy::type_complexity)]
fn masked_body(
    text: &str,
    masks: (bool, bool),
) -> (
    String,
    Vec<std::ops::Range<usize>>,
    Vec<(std::ops::Range<usize>, String)>,
) {
    let found = copycopy_core::mask::find(text, masks.0, masks.1);
    let mut body = String::with_capacity(text.len());
    let mut placeholders = Vec::with_capacity(found.len());
    let mut at = 0;
    for (range, kind) in &found {
        body.push_str(&text[at..range.start]);
        let start = body.len();
        body.push_str(kind.placeholder());
        placeholders.push(start..body.len());
        at = range.end;
    }
    body.push_str(&text[at..]);

    // Inside a masked value, a start goes to the placeholder's start and an end
    // to its end: the link covers the whole of it.
    let moved = |pos: usize, end: bool| {
        let mut shift = 0isize;
        for ((range, _), placeholder) in found.iter().zip(&placeholders) {
            if pos <= range.start {
                break;
            }
            if pos < range.end {
                return if end {
                    placeholder.end
                } else {
                    placeholder.start
                };
            }
            shift = placeholder.end as isize - range.end as isize;
        }
        (pos as isize + shift) as usize
    };
    let links = copycopy_core::links::find(text)
        .into_iter()
        .map(|l| {
            let address = text[l.clone()].to_string();
            (moved(l.start, false)..moved(l.end, true), address)
        })
        .collect();
    (body, placeholders, links)
}

/// The formats the preview can decode — see the `image` features.
fn is_picture(path: &std::path::Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    ["png", "jpg", "jpeg", "gif"]
        .iter()
        .any(|x| ext.eq_ignore_ascii_case(x))
}

#[derive(Debug, Clone)]
pub enum Message {
    Query(String),
    /// A click on that row: select it. A second one copies, see `Activate`.
    Select(usize),
    /// Delete the selected entry, from the button above the preview.
    Delete,
    /// Take the last deletion back.
    Undo,
    /// The time to do so may have passed.
    Forget,
    /// Pin or unpin the selected entry.
    TogglePin,
    /// A cleanup pill in the settings.
    Purge(Purge),
    /// Show or hide the settings in the preview's place.
    ToggleSettings,
    SetSection(settings::Section),
    /// List everything again: no search, no type.
    ShowAll,
    /// Pick a theme from the settings.
    SetTheme(theme::Mode),
    SetLocale(locale::Locale),
    /// Turn auto-paste on or off, from the settings.
    SetAutoPaste(bool),
    /// Start with the session, or stop doing so, from the settings.
    SetAutostart(bool),
    /// Mask email addresses, from the preview's footer or the settings.
    SetHideEmails(bool),
    /// Start or stop editing the selected text, from the Edit button or ⌘E.
    ToggleEdit,
    /// A keystroke, click or paste inside the editor.
    EditAction(iced::widget::text_editor::Action),
    /// Mask secrets, from the same two places.
    SetHideSecrets(bool),
    /// Mask ordinary copies too, from the settings.
    SetHideCopies(bool),
    /// List one type only, or everything with `None`, from the tabs.
    SetKindFilter(Option<Kind>),
    /// Stop the resident, from the settings.
    Quit,
    /// Open a web link from the preview in the default browser.
    OpenLink(String),
    Hover(usize),
    Unhover(usize),
    /// The button lifted before a drag-out started.
    RowDragReleased,
    /// The pointer has moved over a draggable row (image or files) while a
    /// possible drag-out is being watched.
    RowDragMoved(usize, iced::Point),
    /// The native drag session ended; `true` when the row was actually
    /// dropped somewhere, `false` on a cancelled drag.
    RowDragFinished(bool),
    Activate,
    /// Copy the selected entry as it is, this once.
    ActivateAsIs,
    /// Another application came to the front, while an answer is followed.
    Front(Option<String>),
    /// A frame tick, only while the selection is animating.
    Redraw,
    Scrolled(scrollable::Viewport),
    Key(keyboard::Event),
    Backend(BackendKind),
    Captured(Capture),
    Wake(Wake),
    DragWindow,
    ResizeFrom(window::Direction),
    WindowOpened(window::Id),
    /// The event loop is running: what the platform only accepts after
    /// launch can be done now.
    Launched,
    WindowEvent(window::Id, window::Event),
    /// Ask GitHub for the latest release: at launch, then once a day.
    CheckUpdate,
    /// What it answered; `None` when it could not be asked.
    UpdateChecked(Option<String>),
    SetCheckUpdates(bool),
    /// Install the release found (macOS), or open its page (elsewhere).
    InstallUpdate,
    UpdateInstalled(Result<(), String>),
    Shot,
    Screenshotted(iced::window::Screenshot),
}

impl State {
    fn refilter(&mut self) {
        let query = self.query.trim();
        let long_enough = query.chars().count() >= Store::MIN_QUERY;

        self.visible = match (&self.store, long_enough) {
            // Long enough for the trigram index: ask the database, so entries
            // older than the in-memory window are found too.
            (Some(store), true) => match store.search(query, CAPACITY) {
                Ok(items) => items,
                Err(e) => {
                    eprintln!("search failed ({e}) — falling back to memory");
                    self.filter_memory(query)
                }
            },
            _ => self.filter_memory(query),
        };

        let doomed = self.doomed.map(|d| d.hash);
        self.visible.retain(|it| Some(it.hash) != doomed);

        // Counted before the type filter narrows the list: each pill tells how
        // many entries it would show for the current search.
        self.counts = FilterCounts::of_items(&self.visible);
        if let Some(kind) = self.kind_filter {
            self.visible.retain(|it| it.kind == kind);
        }

        pinned_first(&mut self.visible);
        self.hits = match query {
            "" => Vec::new(),
            _ => (self.visible.iter())
                .map(|it| hits(&it.preview, query))
                .collect(),
        };
        // The history too, not only what is listed: the settings count the
        // vanished files of the whole history.
        for item in self.visible.iter().chain(self.history.items()) {
            if let Payload::Files(paths) = &item.payload {
                self.missing
                    .entry(item.hash)
                    .or_insert_with(|| paths.iter().filter(|p| !p.exists()).count());
            }
        }
        let unpinned =
            || (self.history.items().iter()).filter(|it| !it.pinned && Some(it.hash) != doomed);
        self.purgeable = FilterCounts::of_items(unpinned());
        self.gone = unpinned().filter(|it| self.is_gone(it)).count();

        self.selected = self.selected.min(self.visible.len().saturating_sub(1));
        self.update_preview();
    }

    /// A file entry none of whose files exist, as last checked by `refilter`.
    fn is_gone(&self, item: &ClipItem) -> bool {
        matches!(&item.payload, Payload::Files(paths)
            if self.missing.get(&item.hash) == Some(&paths.len()))
    }

    /// Runs a cleanup on its second press; the first only arms it.
    fn purge(&mut self, purge: Purge) -> Task<Message> {
        if self.purge_armed.replace(purge) != Some(purge) {
            return Task::none();
        }
        self.purge_armed = None;
        self.forget_doomed();
        match purge {
            Purge::Kind(kind) => {
                if let Some(store) = &self.store {
                    if let Err(e) = store.purge(kind) {
                        eprintln!("could not purge the history: {e}");
                    }
                }
                self.history
                    .retain(|it| it.pinned || kind.is_some_and(|k| it.kind != k));
            }
            // Few entries, each needing a look at the disk: one by one.
            Purge::Gone => {
                let doomed: Vec<u64> = (self.history.items().iter())
                    .filter(|it| !it.pinned && self.is_gone(it))
                    .map(|it| it.hash)
                    .collect();
                for hash in doomed {
                    self.forget(hash);
                }
            }
        }
        self.refilter();
        Task::none()
    }

    /// Pins or unpins an entry in the database and in the loaded window, so
    /// both agree without reloading.
    fn set_pinned(&mut self, hash: u64, pinned: bool) {
        if let Some(store) = &self.store {
            if let Err(e) = store.set_pinned(hash, pinned) {
                eprintln!("could not persist the pin: {e}");
            }
        }
        if let Some(index) = self.history.items().iter().position(|it| it.hash == hash) {
            self.history.toggle_pin(index);
        }
    }

    /// Takes the selected entry out of the list. It leaves the database later:
    /// see `doomed`.
    fn delete_selected(&mut self) -> Task<Message> {
        if let Some(hash) = self.visible.get(self.selected).map(|it| it.hash) {
            self.forget_doomed();
            self.doomed = Some(Doomed {
                hash,
                at: Instant::now(),
            });
            self.refilter();
        }
        iced::widget::operation::focus(SEARCH_ID)
    }

    /// Makes the last deletion final.
    fn forget_doomed(&mut self) {
        if let Some(doomed) = self.doomed.take() {
            self.forget(doomed.hash);
        }
    }

    fn undo_delete(&mut self) -> Task<Message> {
        let Some(doomed) = self.doomed.take() else {
            return Task::none();
        };
        self.refilter();
        if let Some(row) = self.visible.iter().position(|it| it.hash == doomed.hash) {
            self.select(row);
        }
        Task::batch([
            self.reveal_selected(),
            iced::widget::operation::focus(SEARCH_ID),
        ])
    }

    /// Pins or unpins the selected entry and follows it to its new row.
    fn toggle_pin(&mut self) -> Task<Message> {
        let Some(item) = self.visible.get(self.selected) else {
            return Task::none();
        };
        let (hash, pinned) = (item.hash, !item.pinned);
        self.set_pinned(hash, pinned);
        // Without refiltering, the order would only change on the next
        // query or capture — the entry would appear to stay put.
        self.refilter();
        if let Some(row) = self.visible.iter().position(|it| it.hash == hash) {
            self.select(row);
        }
        self.reveal_selected()
    }

    /// Removes an entry from the database and from the loaded window.
    fn forget(&mut self, hash: u64) {
        if let Some(store) = &self.store {
            if let Err(e) = store.delete(hash) {
                eprintln!("could not delete the entry: {e}");
            }
        }
        if let Some(index) = self.history.items().iter().position(|it| it.hash == hash) {
            self.history.remove(index);
        }
    }

    /// The first row shown whole, which carries the number 1.
    pub fn first_row(&self) -> usize {
        ((self.scroll_y - 1.0) / theme::ROW_H).ceil().max(0.0) as usize
    }

    /// The size it was last given, or the default.
    fn window_size(&self) -> iced::Size {
        let (w, h) = self.config.size.unwrap_or(WINDOW_SIZE);
        iced::Size::new(w.max(MIN_SIZE.0), h.max(MIN_SIZE.1))
    }

    /// Opens or closes the settings, in the preview's place.
    fn set_settings(&mut self, open: bool) -> Task<Message> {
        if self.settings_open == open {
            return Task::none();
        }
        self.settings_open = open;
        self.purge_armed = None;
        self.editing = None;
        iced::widget::operation::focus(SEARCH_ID)
    }

    /// The loaded window, filtered by subsequence. Permissive on purpose: it
    /// answers the first two characters, where a trigram index cannot.
    fn filter_memory(&self, query: &str) -> Vec<ClipItem> {
        let q = query.to_lowercase();
        self.history
            .items()
            .iter()
            .filter(|it| q.is_empty() || subsequence(&it.preview.to_lowercase(), &q))
            .cloned()
            .collect()
    }

    /// Moves the selection: the new row lights at once, the old one fades.
    fn select(&mut self, index: usize) {
        if index != self.selected {
            self.left = self.selected;
            self.fade_out = Animation::new(1.0).duration(SELECT_FADE);
            self.fade_out.go_mut(0.0, Instant::now());
        }
        self.selected = index;
        self.update_preview();
    }

    /// Rebuilds the panel content when the selection is on another entry.
    ///
    /// Here and not in `view()`: for an image it means reading a file, and for
    /// a long text walking it to count and cut. Done per frame, either would
    /// cost the frame rate the materialised `visible` list exists to protect.
    fn update_preview(&mut self) {
        let item = self.visible.get(self.selected);
        let key = item.map(|it| it.hash);
        if key == self.preview_key {
            return;
        }
        self.preview_key = key;
        self.editing = None;
        let l = self.locale();
        let masks = self.masks();
        self.preview = item.map_or(Preview::Empty, |it| Preview::of(it, l, masks));
    }

    /// The colours of the active theme. Read from the configuration, so the
    /// choice lives in one place only.
    pub fn palette(&self) -> theme::Palette {
        self.config.theme.palette()
    }

    /// Corner radius of the card, zero when the configuration asks for square
    /// corners. Read by `view` and by the window's own `transparent` flag, which
    /// has to agree with it: a rounded card over an opaque window would show the
    /// clear colour in the corners.
    pub fn card_radius(&self) -> f32 {
        if self.config.rounded {
            theme::CARD_RADIUS
        } else {
            0.0
        }
    }

    pub fn theme_mode(&self) -> theme::Mode {
        self.config.theme
    }

    pub fn locale(&self) -> locale::Locale {
        self.config.language.unwrap_or(locale::Locale::En)
    }

    pub fn hotkey(&self) -> &str {
        &self.config.hotkey
    }

    pub fn auto_paste(&self) -> bool {
        self.config.auto_paste
    }

    pub fn autostart(&self) -> bool {
        self.config.autostart
    }

    /// Whether emails, then secrets, are masked.
    pub fn masks(&self) -> (bool, bool) {
        (self.config.hide_emails, self.config.hide_secrets)
    }

    pub fn hide_copies(&self) -> bool {
        self.config.hide_copies
    }

    fn flash(&mut self, msg: impl Into<String>) {
        self.flash = Some((msg.into(), Instant::now()));
    }

    fn reveal_selected(&self) -> Task<Message> {
        let top = self.selected as f32 * theme::ROW_H;
        let bottom = top + theme::ROW_H;
        let y = if top < self.scroll_y {
            top
        } else if bottom > self.scroll_y + self.viewport_h {
            bottom - self.viewport_h
        } else {
            return Task::none();
        };
        iced::widget::operation::scroll_to(
            SCROLL_ID,
            scrollable::AbsoluteOffset {
                x: 0.0,
                y: y.max(0.0),
            },
        )
    }

    fn move_selection(&mut self, delta: isize) -> Task<Message> {
        let len = self.visible.len();
        if len == 0 {
            return Task::none();
        }
        let next = ((self.selected as isize + delta).rem_euclid(len as isize)) as usize;
        self.select(next);
        self.reveal_selected()
    }

    /// Puts the list back to its opening state: no query, no scroll, selection
    /// at `home`. Done on the way **in**, never on the way out, so none of it
    /// is ever drawn over a window that is still disappearing.
    fn reset_for_open(&mut self) {
        self.editing = None;
        // Files may have moved or gone while the window was hidden.
        self.missing.clear();
        self.query.clear();
        self.kind_filter = None;
        self.hovered = None;
        self.scroll_y = 0.0;
        self.refilter();
        self.select_home();
    }

    /// Where the selection rests when nothing has moved it: a search puts its
    /// best match on top, and no search at all lands on the newest entry.
    fn home(&self) -> usize {
        match self.query.trim() {
            "" => newest(&self.visible),
            _ => 0,
        }
    }

    /// Lands the selection on `home` at once, without the fade.
    fn select_home(&mut self) {
        self.selected = self.home();
        self.fade_out = Animation::new(0.0).duration(SELECT_FADE);
        self.update_preview();
    }

    fn show(&mut self) -> Task<Message> {
        let refocus = self.set_settings(false);
        self.reset_for_open();
        if let Some(id) = self.window {
            if self.window_shown {
                return refocus;
            }
            // Only when the window really opens: noted while it already shows,
            // the target would be copycopy itself.
            copycopy_platform::paste::remember_target();
            self.target = copycopy_platform::front_app();
            self.window_shown = true;
            self.opened_at = Some(Instant::now());
            return Task::batch([
                window::set_mode(id, window::Mode::Windowed),
                window::gain_focus(id),
                iced::widget::operation::focus(SEARCH_ID),
                // Enough pins push the newest entry below the fold.
                self.reveal_selected(),
            ]);
        }
        copycopy_platform::paste::remember_target();
        self.target = copycopy_platform::front_app();
        self.open_window(true)
    }

    /// Creates the window. Called once, on the first open.
    fn open_window(&mut self, visible: bool) -> Task<Message> {
        let size = self.window_size();
        let position = self
            .config
            .position
            // A screen unplugged since would leave the window out of sight.
            .filter(|&(x, y)| copycopy_platform::on_screen(x, y, size.width, size.height))
            .map(|(x, y)| window::Position::Specific(iced::Point::new(x, y)))
            .unwrap_or(window::Position::Centered);
        let (id, task) = window::open(window::Settings {
            size,
            min_size: Some(MIN_SIZE.into()),
            position,
            visible,
            decorations: false,
            // Must follow the card radius: the corners are only clean because
            // what sits outside the curve is transparent rather than cleared to
            // a colour. See `theme::CARD_RADIUS`.
            transparent: self.config.rounded,
            resizable: true,
            // The mark the taskbar and Alt-Tab show.
            icon: icon::window(),
            level: window::Level::AlwaysOnTop,
            exit_on_close_request: false,
            // The name docks match against `copycopy.desktop` to find the icon:
            // Wayland has no window icon at all, only this app id, and X11 docks
            // read the same string as `WM_CLASS`. iced leaves it empty.
            #[cfg(target_os = "linux")]
            platform_specific: window::settings::PlatformSpecific {
                application_id: "copycopy".to_string(),
                ..Default::default()
            },
            ..Default::default()
        });
        self.window = Some(id);
        self.window_shown = visible;
        self.opened_at = Some(Instant::now());
        task.map(Message::WindowOpened)
    }

    /// Hides the window without destroying it, and resets the search so the
    /// next open starts clean. The resident keeps running.
    fn hide(&mut self) -> Task<Message> {
        // Geometry is only written here: no need to touch the disk on every
        // pixel while the window is being dragged.
        self.config.save();
        self.forget_doomed();
        self.bump_copied();
        // Nothing else visual is reset here. The window needs a rendered frame
        // or two to actually disappear, and whatever is reset now is drawn
        // during them: resetting the selection was seen as the highlight
        // leaving the row just copied and landing on the top one — the first
        // pinned entry, when there is one. `show` starts the next open clean
        // instead.
        self.copied = None;
        if !self.window_shown {
            return Task::none();
        }
        self.window_shown = false;
        match self.window {
            Some(id) => window::set_mode(id, window::Mode::Hidden),
            None => Task::none(),
        }
    }

    /// Sends the entry that was just copied back to the top, in memory and on
    /// disk.
    ///
    /// Called on the way out, never when the copy happens: moving a row the
    /// instant it is clicked makes the list slip under the cursor, which is
    /// what made this feel wrong the first time round. `visible` is left
    /// exactly as the closing window still shows it — `show` rebuilds it from
    /// the new order on the next open, so the move is real but never seen
    /// happening.
    fn bump_copied(&mut self) {
        let Some(Copied { id, hash }) = self.copied else {
            return;
        };
        let at = SystemTime::now();
        if let Some(store) = &self.store {
            if let Err(e) = store.touch(hash, at) {
                eprintln!("could not move the entry back to the top: {e}");
            }
        }
        self.history.touch(id, at);
        if let Some((text, source)) = self.edited.take() {
            self.record(ClipEvent::Text(text), source);
        }
    }

    /// Adds an entry at the top of the history and to the database, as a
    /// capture does.
    fn record(&mut self, event: ClipEvent, source: String) {
        self.history.push(event, source);
        // Copied again while on its way out: it stays.
        if self.history.get(0).map(|it| it.hash) == self.doomed.map(|d| d.hash) {
            self.doomed = None;
        }
        let written = match (&self.store, self.history.get(0)) {
            (Some(store), Some(item)) => {
                match store.insert(item).and_then(|_| store.prune(CAPACITY)) {
                    Ok(_) => matches!(item.payload, Payload::Image { .. })
                        .then(|| store.image_path(item.hash)),
                    Err(e) => {
                        eprintln!("could not persist the entry: {e}");
                        None
                    }
                }
            }
            _ => None,
        };
        // The picture is on disk now, so the entry can point at the file
        // instead of carrying the bytes: `refilter` clones what it keeps,
        // and it runs on every keystroke.
        if let Some(path) = written {
            self.history.offload_image(0, path);
        }
        self.refilter();
    }

    /// Whether the selected entry can be edited: text, shown whole.
    pub fn can_edit(&self) -> bool {
        matches!(self.preview, Preview::Text { cut: false, .. })
    }

    fn toggle_edit(&mut self) -> Task<Message> {
        if self.editing.take().is_some() {
            return iced::widget::operation::focus(SEARCH_ID);
        }
        if !self.can_edit() {
            return Task::none();
        }
        let Some(Payload::Text(text)) = self.visible.get(self.selected).map(|it| &it.payload)
        else {
            return Task::none();
        };
        self.editing = Some(iced::widget::text_editor::Content::with_text(text));
        iced::widget::operation::focus(EDITOR_ID)
    }

    /// Ends a copy: the window goes, which is the confirmation, and with
    /// auto-paste on the entry lands where the user was typing.
    fn finish_copy(&mut self) -> Task<Message> {
        let paste = self.config.auto_paste && copycopy_platform::paste::availability().is_ok();
        let task = self.dismiss();
        if paste {
            // A thread, not the UI: the delay must not freeze the interface.
            std::thread::spawn(|| {
                std::thread::sleep(PASTE_DELAY);
                if let Err(e) = copycopy_platform::paste::send_paste() {
                    eprintln!("auto-paste failed: {e}");
                }
            });
        }
        task
    }

    /// Hides the window and hands the focus back to the application the user
    /// came from, auto-paste or not. On macOS hiding alone leaves copycopy the
    /// active application with no window: the keyboard went nowhere until the
    /// user clicked. Only for closes copycopy initiates while focused — after a
    /// focus loss or a drop the user is already elsewhere.
    fn dismiss(&mut self) -> Task<Message> {
        // Before hiding, while this window still holds the foreground:
        // Windows and macOS only let the active process give the focus away.
        copycopy_platform::paste::restore_target();
        self.hide()
    }

    /// Narrows the list to one type, or lists everything again with `None`.
    fn set_kind_filter(&mut self, kind: Option<Kind>) -> Task<Message> {
        self.kind_filter = kind;
        self.select(0);
        self.refilter();
        Task::batch([
            self.reveal_selected(),
            iced::widget::operation::focus(SEARCH_ID),
        ])
    }

    /// Stops the resident for good: the configuration is written and the daemon
    /// exits. Not to be confused with `hide`, which only puts the window away
    /// while capture carries on.
    fn quit(&mut self) -> Task<Message> {
        self.config.save();
        self.forget_doomed();
        // `iced::exit` only files a request that the event loop reads when it
        // next wakes. With a window open something wakes it within a frame;
        // a resident that never opened one sleeps on, and `--quit` was seen
        // answering "ok" and leaving the process running. So a fallback stops
        // the process if the loop has not let go shortly after. What it skips
        // is harmless: the configuration is saved just above, every database
        // write is already committed, and the system drops the global shortcut
        // with the process.
        std::thread::spawn(|| {
            std::thread::sleep(QUIT_GRACE);
            eprintln!("event loop did not stop, exiting the process");
            std::process::exit(0);
        });
        iced::exit()
    }

    fn toggle(&mut self) -> Task<Message> {
        if self.window_shown {
            self.hide()
        } else {
            self.show()
        }
    }

    /// What a text becomes on the clipboard, with the numbers it used kept.
    fn outgoing(&mut self, text: &str, masks: (bool, bool)) -> copycopy_core::mask::Outgoing {
        let before = self.vault.next();
        let out = self.vault.outgoing(text, masks.0, masks.1, Instant::now());
        if self.vault.next() != before {
            if let Some(store) = &self.store {
                if let Err(e) = store.set_next_mask(self.vault.next()) {
                    eprintln!("could not keep the placeholder numbers: {e}");
                }
            }
        }
        out
    }

    /// An ordinary copy, made in another application: hides its values on the
    /// clipboard itself, and follows it when it is an answer to fill in.
    fn hide_copy(&mut self, text: &str, source: String) {
        let masks = match self.config.hide_copies {
            true => self.masks(),
            false => (false, false),
        };
        let out = self.outgoing(text, masks);
        if out.hidden != text && !self.setter.replace(text, &out.hidden) {
            return;
        }
        if let Some(restored) = out.restored {
            let mut from = vec![source];
            from.extend(copycopy_platform::front_app());
            self.answer = Some(Answer {
                hidden: out.hidden,
                restored,
                from,
                shown: false,
                at: Instant::now(),
            });
        }
    }

    /// Puts the version of the answer that suits `front` on the clipboard.
    fn follow_answer(&mut self, front: Option<&str>) {
        let Some(answer) = &mut self.answer else {
            return;
        };
        let old = answer.at.elapsed() >= copycopy_core::mask::KEEP;
        let show = !old && Answer::may_show(&answer.from, front);
        if show != answer.shown {
            let (now, next) = match show {
                true => (&answer.hidden, &answer.restored),
                false => (&answer.restored, &answer.hidden),
            };
            if !self.setter.replace(now, next) {
                // Something else was copied since.
                self.answer = None;
                return;
            }
            answer.shown = show;
        }
        if old {
            self.answer = None;
        }
    }

    /// Copies the selected entry. `as_is` hides nothing, this once.
    fn activate(&mut self, as_is: bool) -> Task<Message> {
        let Some(item) = self.visible.get(self.selected) else {
            eprintln!(
                "copy: nothing at row {} of {}",
                self.selected,
                self.visible.len()
            );
            return Task::none();
        };
        // Masked on the way out only, when a box is ticked: the preview shows
        // the entry as it is, and the stored entry keeps the original.
        let edited = match (&self.editing, &item.payload) {
            (Some(content), Payload::Text(original)) => {
                Some(content.text()).filter(|t| t != original)
            }
            _ => None,
        };
        let source = item.source.clone();
        let copied = Copied {
            id: item.id,
            hash: item.hash,
        };
        let payload = match &edited {
            Some(text) => Payload::Text(text.clone()),
            None => item.payload.clone(),
        };
        self.answer = None;
        let payload = match payload {
            Payload::Text(text) if as_is => {
                let out = self.outgoing(&text, (false, false));
                Payload::Text(out.restored.unwrap_or(text))
            }
            Payload::Text(text) => {
                let out = self.outgoing(&text, self.masks());
                match out.restored {
                    Some(restored) => {
                        let from = vec![source.clone()];
                        // Decided now: auto-paste would not wait for the
                        // other application to be seen in front.
                        let shown = Answer::may_show(&from, self.target.as_deref());
                        let text = if shown { &restored } else { &out.hidden }.clone();
                        self.answer = Some(Answer {
                            hidden: out.hidden,
                            restored,
                            from,
                            shown,
                            at: Instant::now(),
                        });
                        Payload::Text(text)
                    }
                    None => Payload::Text(out.hidden),
                }
            }
            other => other,
        };
        match self.setter.set(&payload) {
            Ok(()) => {
                eprintln!("copy: row {} sent to the clipboard", self.selected);
                self.copied = Some(copied);
                // Unmasked: the history keeps what the user wrote, as it
                // keeps every original.
                self.edited = edited.map(|text| (text, source));
                self.finish_copy()
            }
            Err(e) => {
                // Console as well as the window: a message there lasts three
                // seconds and is easy to miss, and this is the failure that
                // reads as "nothing happened".
                eprintln!("copy failed: {e}");
                let what = self.locale().tr("échec de la copie : ", "copy failed: ");
                self.flash(format!("{what}{e}"));
                Task::none()
            }
        }
    }
}

/// Pinned entries float to the top. The sort is stable, so recency is preserved
/// inside each group. The database already returns rows in this order; this
/// keeps the in-memory path consistent with it.
fn pinned_first(items: &mut [ClipItem]) {
    items.sort_by_key(|it| !it.pinned);
}

/// The row of the newest entry, which pins may have pushed down. The
/// database keeps times to the second, so ties happen: they go to an unpinned
/// entry first, then to the higher row, which is the recency order.
fn newest(items: &[ClipItem]) -> usize {
    (0..items.len())
        .max_by_key(|&i| (items[i].at, !items[i].pinned, std::cmp::Reverse(i)))
        .unwrap_or(0)
}

/// The row a keystroke in the empty search field names, if it is a number from
/// 1 to `NUMBERED`. Read from what the field reports rather than from the key:
/// the field has the focus and swallows it, and on a French keyboard the digit
/// is only known once Shift has been applied.
fn numbered(before: &str, after: &str) -> Option<usize> {
    let n = after.parse::<usize>().ok()?;
    (before.is_empty() && after.len() == 1 && (1..=NUMBERED).contains(&n)).then(|| n - 1)
}

fn subsequence(haystack: &str, needle: &str) -> bool {
    let mut it = haystack.chars();
    needle.chars().all(|c| it.any(|h| h == c))
}

/// Where `query` sits in `title`, as byte ranges for the row to paint: the
/// fragment when it appears whole, which is what the trigram index matches,
/// otherwise the letters of the subsequence the in-memory filter accepted.
/// Empty when neither fits, and the row is then drawn plain.
fn hits(title: &str, query: &str) -> Vec<std::ops::Range<usize>> {
    let same = |a: char, b: char| a == b || a.to_lowercase().eq(b.to_lowercase());
    let chars: Vec<(usize, char)> = title.char_indices().collect();
    let needle: Vec<char> = query.chars().collect();
    let end = |i: usize| chars.get(i).map_or(title.len(), |&(at, _)| at);
    if needle.is_empty() {
        return Vec::new();
    }
    if let Some(start) = chars
        .windows(needle.len())
        .position(|w| w.iter().zip(&needle).all(|(&(_, h), &n)| same(h, n)))
    {
        let whole = chars[start].0..end(start + needle.len());
        return vec![whole];
    }

    let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
    let mut wanted = needle.iter().peekable();
    for (i, &(at, h)) in chars.iter().enumerate() {
        let Some(&&n) = wanted.peek() else { break };
        if same(h, n) {
            wanted.next();
            match ranges.last_mut() {
                Some(last) if last.end == at => last.end = end(i + 1),
                _ => ranges.push(at..end(i + 1)),
            }
        }
    }
    if wanted.peek().is_some() {
        return Vec::new();
    }
    ranges
}

// --------------------------------------------------------------- lifecycle

#[derive(Clone)]
struct Args {
    open: bool,
    demo: bool,
    query: String,
    screenshot: Option<std::path::PathBuf>,
    seconds: u64,
    /// Scroll offset to apply on open. Only useful to check, in a screenshot,
    /// that the virtualisation spacers stay aligned with the real scroll
    /// position.
    scroll: Option<f32>,
    /// Open with the settings showing. Only useful to check them in a
    /// screenshot: they are otherwise reached with a click.
    settings: Option<settings::Section>,
    /// Open with this row selected rather than the newest entry. Only useful to
    /// stage a screenshot: the window's own keys cannot be driven from here.
    select: Option<usize>,
    /// Open with a type filter applied (`text`, `code`, `url`, `image`, `files`).
    /// Only useful to check the filter band in a screenshot.
    filter: Option<Kind>,
}

fn parse_args() -> Args {
    let a: Vec<String> = std::env::args().collect();
    let val = |name: &str| -> Option<String> {
        a.iter()
            .position(|x| x == name)
            .and_then(|i| a.get(i + 1))
            .cloned()
    };
    let screenshot = val("--screenshot").map(std::path::PathBuf::from);
    // `--hidden`: start without a window even in screenshot mode, so we can
    // check that the resident really captures with the window closed.
    let hidden = a.iter().any(|x| x == "--hidden");
    Args {
        open: !hidden && (a.iter().any(|x| x == "--open" || x == "--show") || screenshot.is_some()),
        demo: a.iter().any(|x| x == "--demo"),
        query: val("--query").unwrap_or_default(),
        screenshot,
        seconds: val("--for").and_then(|v| v.parse().ok()).unwrap_or(1),
        scroll: val("--scroll").and_then(|v| v.parse().ok()),
        settings: a.iter().any(|x| x == "--settings").then(|| {
            val("--settings")
                .and_then(|v| settings::Section::parse(&v))
                .unwrap_or_default()
        }),
        select: val("--select").and_then(|v| v.parse().ok()),
        filter: val("--filter").and_then(|v| match v.as_str() {
            "text" => Some(Kind::Text),
            "code" => Some(Kind::Code),
            "url" => Some(Kind::Url),
            "image" | "images" => Some(Kind::Image),
            "files" => Some(Kind::Files),
            _ => None,
        }),
    }
}

/// Where the application icons live: one PNG per source, beside the database.
fn icon_dir(dir: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    dir.map(|d| d.join("icons"))
}

/// A file name that cannot escape the folder, whatever the application is
/// called: a source string comes from another program and can hold a slash, a
/// backslash, or a run of dots.
///
/// The extension is `.icon` and not `.png` on purpose. The file is not a PNG:
/// it carries the exact source name on its first line, then the image — because
/// sanitising the name loses information no reverse could recover. Calling it
/// `.png` would be a lie to whoever opens the folder.
fn icon_file(source: &str) -> String {
    let safe: String = source
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    format!("{safe}.icon")
}

/// Reads back what earlier sessions learnt. A missing folder is the normal
/// first run, not a failure.
fn load_icons(
    dir: Option<&std::path::Path>,
) -> std::collections::HashMap<String, iced::widget::image::Handle> {
    let mut icons = std::collections::HashMap::new();
    let Some(path) = icon_dir(dir) else {
        return icons;
    };
    let Ok(entries) = std::fs::read_dir(&path) else {
        return icons;
    };
    for entry in entries.flatten() {
        let file = entry.path();
        if file.extension().is_none_or(|e| e != "icon") {
            continue;
        }
        // The source is read from inside the file: its name is sanitised and
        // cannot be turned back into what it came from.
        let Ok(bytes) = std::fs::read(&file) else {
            continue;
        };
        let Some((source, png)) = split_icon(&bytes) else {
            continue;
        };
        let _ = icons.insert(source, iced::widget::image::Handle::from_bytes(png));
    }
    icons
}

/// The source name is kept in front of the PNG, on its own line, so a
/// sanitised file name never has to be reversed.
fn split_icon(bytes: &[u8]) -> Option<(String, Vec<u8>)> {
    let cut = bytes.iter().position(|b| *b == b'\n')?;
    let source = String::from_utf8(bytes[..cut].to_vec()).ok()?;
    Some((source, bytes[cut + 1..].to_vec()))
}

/// Keeps an icon the backend just sent, once per application. Failing to write
/// it to disk costs the next session a relearn, never the running one.
fn remember_icon(state: &mut State, source: &str, icon: Option<Vec<u8>>) {
    let Some(png) = icon else { return };
    if source.is_empty() || state.icons.contains_key(source) {
        return;
    }
    let _ = state.icons.insert(
        source.to_string(),
        iced::widget::image::Handle::from_bytes(png.clone()),
    );
    let Some(dir) = icon_dir(state.data_dir.as_deref()) else {
        return;
    };
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let mut body = format!("{source}\n").into_bytes();
    body.extend_from_slice(&png);
    let _ = std::fs::write(dir.join(icon_file(source)), body);
}

/// The state as it opens, from what `boot` read. Apart from it so the tests can
/// have one with neither the real settings nor a global shortcut.
fn first_state(
    args: Args,
    config: Config,
    history: History,
    store: Option<Store>,
    dir: Option<std::path::PathBuf>,
    hotkeys: hotkey::Hotkeys,
) -> State {
    let mut state = State {
        history,
        visible: Vec::new(),
        query: args.query,
        preview: Preview::Empty,
        preview_key: None,
        settings_open: args.settings.is_some(),
        section: args.settings.unwrap_or_default(),
        kind_filter: args.filter,
        counts: FilterCounts::default(),
        hits: Vec::new(),
        purgeable: FilterCounts::default(),
        gone: 0,
        purge_armed: None,
        data_dir: dir.clone(),
        icons: load_icons(dir.as_deref()),
        missing: std::collections::HashMap::new(),
        selected: 0,
        left: 0,
        fade_out: Animation::new(0.0).duration(SELECT_FADE),
        hovered: None,
        scroll_y: 0.0,
        viewport_h: 8.0 * theme::ROW_H,
        doomed: None,
        flash: None,
        copied: None,
        setter: Setter::new(),
        vault: copycopy_core::mask::Vault::new(store.as_ref().map_or(1, Store::next_mask)),
        answer: None,
        target: None,
        store,
        config,
        window: None,
        window_shown: false,
        press: None,
        opened_at: None,
        // In screenshot mode the window must not close on its own for lack of
        // focus.
        close_on_blur: args.screenshot.is_none(),
        editing: None,
        update: None,
        updating: false,
        edited: None,
        shot_path: args.screenshot,
        shot_after: Duration::from_secs(args.seconds),
        shot_done: false,
        _hotkeys: hotkeys,
    };
    state.refilter();
    // `--open` goes straight to `open_window`, past `reset_for_open`.
    state.select_home();
    if let Some(row) = args.select {
        state.selected = row.min(state.visible.len().saturating_sub(1));
        state.fade_out = Animation::new(0.0).duration(SELECT_FADE);
        state.update_preview();
    }

    state
}

fn boot() -> (State, Task<Message>) {
    let args = parse_args();
    let mut config = Config::load();
    // Before the file is written, so a preference the system no longer agrees
    // with is corrected on disk in the same breath.
    let autostart = autostart::reconcile(config.autostart);
    if autostart != config.autostart {
        println!("autostart: entry removed outside the application");
        config.autostart = autostart;
        config.save();
    }
    if let Some(path) = config.write_default_if_missing() {
        println!("configuration : {}", path.display());
    }

    // The hotkey manager must be created on the main thread (macOS) and on
    // the thread owning the event loop (Windows): `boot` satisfies both.
    let hotkeys = hotkey::register(&config.hotkey);
    println!(
        "shortcut: {}{}",
        hotkeys.status,
        if hotkeys.registered {
            ""
        } else {
            "  ← not active"
        }
    );
    println!("`copycopy --show` opens the window, `--quit` stops the resident\n");

    // `--demo` gets its own database rather than bypassing persistence: the
    // point of the demo is to exercise the real behaviour — pinning, restart,
    // search — without pouring sample data into the real history.
    let dir = config::base_dir().map(|dir| if args.demo { dir.join("demo") } else { dir });
    let store = match &dir {
        Some(dir) => match Store::open(dir) {
            Ok(store) => {
                println!("database: {}", dir.join("copycopy.db").display());
                // Pictures whose rows are long gone: nothing can reach them,
                // and nothing else would ever remove them.
                match store.sweep_orphan_images() {
                    Ok(0) => {}
                    Ok(n) => println!("{n} orphan image file(s) removed"),
                    Err(e) => eprintln!("could not sweep orphan images: {e}"),
                }
                Some(store)
            }
            Err(e) => {
                eprintln!("database unavailable ({e}) — history will not persist");
                None
            }
        },
        None => None,
    };

    let mut history = History::new(CAPACITY);
    match &store {
        Some(store) => {
            if args.demo && store.count().unwrap_or(0) == 0 {
                let mut seed = History::new(CAPACITY);
                seed_demo(&mut seed);
                // Oldest first, so the row ids follow the same order and break
                // ties between entries written in the same second.
                for item in seed.items().iter().rev() {
                    let _ = store.insert(item);
                }
                println!("demo data seeded");
            }
            // Oldest first again: pushing them replays the original order and
            // the in-memory list comes out newest first, as it would have live.
            match store.recent(CAPACITY) {
                Ok(items) => {
                    for item in items.into_iter().rev() {
                        history.push_stored(item);
                    }
                    println!("{} entries restored", history.len());
                }
                Err(e) => eprintln!("could not read the history: {e}"),
            }
        }
        // No database: the demo still has to show something.
        None if args.demo => seed_demo(&mut history),
        None => {}
    }

    let mut state = first_state(args.clone(), config, history, store, dir, hotkeys);
    // Not set here: iced boots the program before the event loop runs, so
    // before AppKit has finished launching, and finishing launching puts the
    // default icon back over ours. A task only runs once the loop does.
    let mut tasks = vec![Task::done(Message::Launched)];
    // Not from the demo or a screenshot run: those are the workbench.
    if !args.demo && state.shot_path.is_none() {
        tasks.push(Task::done(Message::CheckUpdate));
    }
    if args.open {
        tasks.push(state.open_window(true));
    }
    if let Some(y) = args.scroll {
        tasks.push(iced::widget::operation::scroll_to(
            SCROLL_ID,
            scrollable::AbsoluteOffset { x: 0.0, y },
        ));
    }
    (state, Task::batch(tasks))
}

/// Every message passes through here. When one moved the selection onto
/// another entry, the panel goes back to its top: the scroll offset belongs to
/// the widget, not to the entry, so a long text read halfway down would open
/// the next entry halfway down as well.
fn update(state: &mut State, message: Message) -> Task<Message> {
    let before = state.preview_key;
    let task = handle(state, message);
    if state.preview_key == before {
        return task;
    }
    Task::batch([
        task,
        iced::widget::operation::snap_to(PREVIEW_ID, scrollable::RelativeOffset::START),
    ])
}

fn handle(state: &mut State, message: Message) -> Task<Message> {
    match message {
        Message::Query(q) => {
            if let Some(n) = numbered(&state.query, &q) {
                let row = state.first_row() + n;
                if !state.settings_open && row < state.visible.len() {
                    state.select(row);
                    return state.activate(false);
                }
            }
            state.query = q;
            state.refilter();
            state.select(state.home());
            state.reveal_selected()
        }
        Message::Select(index) => {
            state.select(index);
            state.press = Some(Press {
                index,
                origin: None,
            });
            // Going back to the list is asking to see an entry.
            state.set_settings(false)
        }
        Message::RowDragReleased => {
            state.press = None;
            Task::none()
        }
        Message::RowDragMoved(index, pos) => {
            let Some(watch) = state.press.as_mut().filter(|w| w.index == index) else {
                return Task::none();
            };
            let Some(origin) = watch.origin else {
                watch.origin = Some(pos);
                return Task::none();
            };
            // A few pixels of slack: without it, the drag would start on the
            // same tiny jitter that a plain click already produces.
            const THRESHOLD: f32 = 6.0;
            if origin.distance(pos) < THRESHOLD {
                return Task::none();
            }
            state.press = None;
            let paths = state
                .visible
                .get(index)
                .and_then(|item| match &item.payload {
                    Payload::Image { data, .. } => data.path().map(|p| vec![p.to_path_buf()]),
                    Payload::Files(paths) => Some(paths.clone()),
                    Payload::Text(_) => None,
                })
                // Only what still exists. A file moved or deleted since the
                // copy cannot be dragged anywhere, and some dead paths are
                // worse than useless: the `/.file/id=…` references stored
                // before Finder URLs were resolved make `NSURL` return nil,
                // and the `drag` crate panics on that, aborting the process.
                .map(|paths| paths.into_iter().filter(|p| p.exists()).collect::<Vec<_>>())
                .filter(|paths| !paths.is_empty());
            let (Some(paths), Some(id)) = (paths, state.window) else {
                return Task::none();
            };
            window::run(id, move |window| drag::start(window, paths.clone()))
                .map(Message::RowDragFinished)
        }
        // Dropped, not merely released: dragging a row out already delivers
        // it, the same way opening a link already does — closing behind it
        // is what a paste-and-switch would have done by hand. A cancelled
        // drag leaves the window open, since nothing actually happened.
        Message::RowDragFinished(dropped) => {
            if dropped {
                state.hide()
            } else {
                Task::none()
            }
        }
        Message::Purge(purge) => state.purge(purge),
        Message::Delete => state.delete_selected(),
        Message::Undo => state.undo_delete(),
        Message::Forget => {
            if state.doomed.is_some_and(|d| d.at.elapsed() >= UNDO) {
                state.forget_doomed();
            }
            Task::none()
        }
        Message::TogglePin => state.toggle_pin(),
        Message::ShowAll => {
            state.kind_filter = None;
            Task::batch([
                Task::done(Message::Query(String::new())),
                iced::widget::operation::focus(SEARCH_ID),
            ])
        }
        Message::OpenLink(link) => {
            // Checked again here, whatever built the link: this string came out
            // of the clipboard, and only a web address may reach the system.
            if !copycopy_core::links::is_openable(&link) {
                eprintln!("link refused: {link:?}");
                return Task::none();
            }
            match open::that_detached(&link) {
                // The browser is where the user is going: get out of its way.
                Ok(()) => state.hide(),
                Err(e) => {
                    eprintln!("could not open {link}: {e}");
                    let what = state.locale().tr(
                        "impossible d'ouvrir le lien : ",
                        "could not open the link: ",
                    );
                    state.flash(format!("{what}{e}"));
                    Task::none()
                }
            }
        }
        Message::ToggleSettings => state.set_settings(!state.settings_open),
        Message::SetSection(section) => {
            state.section = section;
            state.purge_armed = None;
            Task::none()
        }
        Message::SetTheme(mode) => {
            state.config.theme = mode;
            state.config.save();
            Task::none()
        }
        Message::SetLocale(language) => {
            state.config.language = Some(language);
            state.config.save();
            Task::none()
        }
        Message::ToggleEdit => state.toggle_edit(),
        Message::EditAction(action) => {
            if let Some(content) = &mut state.editing {
                content.perform(action);
            }
            Task::none()
        }
        Message::SetHideEmails(on) => {
            state.config.hide_emails = on;
            state.config.save();
            // The preview shows what the paste will give.
            state.preview_key = None;
            state.update_preview();
            Task::none()
        }
        Message::SetHideSecrets(on) => {
            state.config.hide_secrets = on;
            state.config.save();
            state.preview_key = None;
            state.update_preview();
            Task::none()
        }
        Message::SetHideCopies(on) => {
            state.config.hide_copies = on;
            state.config.save();
            Task::none()
        }
        Message::SetAutoPaste(on) => {
            state.config.auto_paste = on;
            state.config.save();
            Task::none()
        }
        Message::SetAutostart(on) => {
            // The preference only changes if the system accepted it: a switch
            // that moves while nothing was written would be a lie.
            match autostart::set(on) {
                Ok(()) => {
                    state.config.autostart = on;
                    state.config.save();
                }
                Err(e) => {
                    eprintln!("autostart: {e}");
                    let what = state.locale().tr("démarrage automatique : ", "autostart: ");
                    state.flash(format!("{what}{e}"));
                }
            }
            Task::none()
        }
        Message::SetKindFilter(kind) => state.set_kind_filter(kind),
        Message::Quit => state.quit(),
        Message::Hover(index) => {
            state.hovered = Some(index);
            Task::none()
        }
        Message::Unhover(index) => {
            // Only clear when the row being left is the one on record. Moving
            // up the list, the row being entered publishes before the one being
            // left — an unconditional clear would wipe the hover that just
            // arrived, which is why hovering looked random.
            if state.hovered == Some(index) {
                state.hovered = None;
            }
            Task::none()
        }
        Message::Activate => state.activate(false),
        Message::ActivateAsIs => state.activate(true),
        Message::Front(front) => {
            state.follow_answer(front.as_deref());
            Task::none()
        }
        Message::Redraw => Task::none(),
        Message::Scrolled(viewport) => {
            state.scroll_y = viewport.absolute_offset().y;
            state.viewport_h = viewport.bounds().height;
            Task::none()
        }
        Message::Backend(kind) => {
            // Console rather than the window: it tells the developer which
            // backend won, and has no place in the window.
            println!("capture backend: {}", kind.label());
            Task::none()
        }
        Message::Captured(capture) => {
            // What we wrote to the clipboard ourselves is not a capture. The
            // content hash cannot tell: an image goes out re-encoded, so it
            // comes back with different bytes and used to land in the history
            // as a new entry on every paste-back.
            if state.setter.echoes(&capture.event) {
                return Task::none();
            }
            remember_icon(state, &capture.source, capture.icon);
            state.answer = None;
            // The clipboard first, the history after: whoever pastes is not
            // waiting for the database. The history keeps the original.
            if let ClipEvent::Text(text) = &capture.event {
                state.hide_copy(text, capture.source.clone());
            }
            state.record(capture.event, capture.source);
            Task::none()
        }
        Message::Key(event) => handle_key(state, event),
        Message::Wake(Wake::Hotkey) => {
            // Deliberately visible: for anyone starting the resident at login,
            // this is the only way to tell whether the shortcut fires.
            println!("shortcut pressed");
            state.toggle()
        }
        // The same as a drop reported at once, on Windows.
        Message::Wake(Wake::Dropped) => state.hide(),
        Message::Wake(Wake::Command(cmd)) => match cmd.as_str() {
            ipc::SHOW => state.show(),
            ipc::QUIT => state.quit(),
            _ => Task::none(),
        },
        Message::CheckUpdate if state.config.check_updates && !state.updating => {
            Task::perform(blocking(update::latest), |v| {
                Message::UpdateChecked(v.flatten())
            })
        }
        Message::CheckUpdate => Task::none(),
        Message::UpdateChecked(latest) => {
            match &latest {
                Some(v) => println!("update: latest release {v}"),
                None => eprintln!("update: could not check"),
            }
            // A failed check keeps what an earlier one found.
            if let Some(v) = latest {
                state.update = update::is_newer(&v, env!("CARGO_PKG_VERSION")).then_some(v);
            }
            Task::none()
        }
        Message::SetCheckUpdates(on) => {
            state.config.check_updates = on;
            state.config.save();
            if on {
                Task::done(Message::CheckUpdate)
            } else {
                state.update = None;
                Task::none()
            }
        }
        Message::InstallUpdate => {
            let Some(version) = state.update.clone() else {
                return Task::none();
            };
            if !update::installable() {
                let page = format!("{}/tag/v{version}", update::RELEASES);
                if let Err(e) = open::that_detached(&page) {
                    eprintln!("could not open {page}: {e}");
                }
                return Task::none();
            }
            state.updating = true;
            Task::perform(blocking(move || update::install(&version)), |r| {
                Message::UpdateInstalled(r.unwrap_or_else(|| Err("the update stopped".into())))
            })
        }
        Message::UpdateInstalled(Ok(())) => {
            println!("update: installed, restarting");
            state.quit()
        }
        Message::UpdateInstalled(Err(e)) => {
            eprintln!("update: {e}");
            state.updating = false;
            let what = state
                .locale()
                .tr("mise à jour impossible : ", "could not update: ");
            state.flash(format!("{what}{e}"));
            Task::none()
        }
        Message::Launched => {
            #[cfg(target_os = "macos")]
            icon::set_dock();
            Task::none()
        }
        Message::WindowOpened(id) => {
            state.window = Some(id);
            state.opened_at = Some(Instant::now());
            state.window_shown = true;
            Task::batch([
                window::gain_focus(id),
                iced::widget::operation::focus(SEARCH_ID),
                taskbar_icon(id),
            ])
        }
        Message::DragWindow => match state.window {
            #[cfg(target_os = "macos")]
            Some(id) => window::run(id, drag::move_window).discard(),
            #[cfg(not(target_os = "macos"))]
            Some(id) => window::drag(id),
            None => Task::none(),
        },
        Message::ResizeFrom(direction) => match state.window {
            Some(id) => window::drag_resize(id, direction),
            None => Task::none(),
        },
        Message::WindowEvent(id, event) => match event {
            window::Event::Moved(point) => {
                state.config.position = Some((point.x, point.y));
                Task::none()
            }
            window::Event::Resized(size) => {
                state.config.size = Some((size.width, size.height));
                Task::none()
            }
            window::Event::Closed => {
                if state.window == Some(id) {
                    state.window = None;
                    state.window_shown = false;
                }
                Task::none()
            }
            window::Event::CloseRequested => state.hide(),
            window::Event::Unfocused => {
                let settled = state.opened_at.is_some_and(|t| t.elapsed() > FOCUS_GRACE);
                if state.close_on_blur && settled && state.window_shown && state.window == Some(id)
                {
                    state.hide()
                } else {
                    Task::none()
                }
            }
            _ => Task::none(),
        },
        Message::Shot => {
            let elapsed = BOOT.get().map(|b| b.elapsed()).unwrap_or_default();
            if state.shot_path.is_none() || state.shot_done || elapsed < state.shot_after {
                return Task::none();
            }
            let Some(id) = state.window else {
                return Task::none();
            };
            state.shot_done = true;
            window::screenshot(id).map(Message::Screenshotted)
        }
        Message::Screenshotted(shot) => {
            if let Some(path) = state.shot_path.clone() {
                let (w, h) = (shot.size.width, shot.size.height);
                if let Some(raw) = image::RgbaImage::from_raw(w, h, shot.rgba.to_vec()) {
                    let buf = flatten(&raw);
                    match buf.save(&path) {
                        Ok(()) => println!("screenshot written: {} ({w}×{h})", path.display()),
                        Err(e) => eprintln!("screenshot failed: {e}"),
                    }
                }
            }
            iced::exit()
        }
    }
}

/// Flattens the screenshot onto a neutral background, so any transparent area
/// shows up as grey rather than black.
fn flatten(src: &image::RgbaImage) -> image::RgbaImage {
    const BG: [u8; 3] = [0x33, 0x36, 0x3E];
    let mut out = image::RgbaImage::new(src.width(), src.height());
    for (x, y, px) in src.enumerate_pixels() {
        let a = px[3] as f32 / 255.0;
        let mix = |c: u8, b: u8| (c as f32 * a + b as f32 * (1.0 - a)) as u8;
        out.put_pixel(
            x,
            y,
            image::Rgba([mix(px[0], BG[0]), mix(px[1], BG[1]), mix(px[2], BG[2]), 255]),
        );
    }
    out
}

fn handle_key(state: &mut State, event: keyboard::Event) -> Task<Message> {
    use keyboard::key::Named;
    use keyboard::{Event, Key};

    let Event::KeyPressed { key, modifiers, .. } = event else {
        return Task::none();
    };
    let ctrl = modifiers.control();

    if let Key::Character(c) = &key {
        if modifiers.command() && c.as_str() == "e" {
            return state.toggle_edit();
        }
    }
    // Every key reaches this listener, the editor's included: while editing,
    // Enter, Delete and the arrows belong to the text. ⌘↩ copies through the
    // editor's own key binding.
    if state.editing.is_some() {
        return match key {
            Key::Named(Named::Escape) => state.toggle_edit(),
            Key::Character(c) if modifiers.command() && c.as_str() == "q" => state.quit(),
            _ => Task::none(),
        };
    }

    match key {
        // Esc closes the window, not the resident.
        Key::Named(Named::Escape) if state.settings_open => {
            // One step back at a time: the settings first, the window next.
            state.set_settings(false)
        }
        // A search is cleared before the window closes, as in any launcher.
        // The field has just dropped its focus on that same Escape: give it
        // back, or the next keystroke would go nowhere.
        Key::Named(Named::Escape) if !state.query.is_empty() => Task::batch([
            Task::done(Message::Query(String::new())),
            iced::widget::operation::focus(SEARCH_ID),
        ]),
        Key::Named(Named::Escape) => state.dismiss(),
        // Shift: as it is, for the address one signs in with.
        Key::Named(Named::Enter) => state.activate(modifiers.shift()),
        Key::Named(Named::ArrowDown) => state.move_selection(1),
        Key::Named(Named::ArrowUp) => state.move_selection(-1),
        Key::Named(Named::PageDown) => state.move_selection(6),
        // Delete alongside Ctrl-D: it is the key one reaches for.
        Key::Named(Named::Delete) => state.delete_selected(),
        Key::Named(Named::PageUp) => state.move_selection(-6),
        // Home and End are left to the search field: inside a text input,
        // moving the caret is what you expect.
        // `command` is the platform's own modifier: Cmd on macOS, Ctrl elsewhere.
        Key::Character(c) if modifiers.command() && c.as_str() == "q" => state.quit(),
        Key::Character(c) if ctrl => match c.as_str() {
            "n" => state.move_selection(1),
            "p" => state.move_selection(-1),
            "b" => state.toggle_pin(),
            "d" => state.delete_selected(),
            // Ctrl+1 to Ctrl+6: the type tabs, left to right.
            digit @ ("1" | "2" | "3" | "4" | "5" | "6") => {
                let index = digit.parse::<usize>().unwrap_or(1) - 1;
                state.set_kind_filter(FILTERS[index].2)
            }
            _ => Task::none(),
        },
        _ => Task::none(),
    }
}

// -------------------------------------------------------- subscriptions

/// Capture runs on its own thread and is bridged into the iced runtime as a
/// stream. No polling on the UI side: a capture wakes the resident up.
fn clipboard_stream() -> impl iced::futures::Stream<Item = Message> {
    iced::stream::channel(64, async |mut output| {
        use iced::futures::{SinkExt, StreamExt};

        let backend = std::env::args()
            .position(|a| a == "--backend")
            .and_then(|i| std::env::args().nth(i + 1));
        let watcher = match copycopy_platform::start(backend.as_deref()) {
            Ok(w) => w,
            Err(e) => {
                eprintln!("capture unavailable: {e}");
                return;
            }
        };
        let _ = output.send(Message::Backend(watcher.kind)).await;

        let (tx, mut rx) = iced::futures::channel::mpsc::unbounded();
        std::thread::Builder::new()
            .name("copycopy-bridge".into())
            .spawn(move || {
                while let Ok(capture) = watcher.rx.recv() {
                    if tx.unbounded_send(capture).is_err() {
                        return;
                    }
                }
            })
            .expect("bridge thread");

        while let Some(capture) = rx.next().await {
            if output.send(Message::Captured(capture)).await.is_err() {
                return;
            }
        }
    })
}

/// Wake-ups from the global shortcut and the IPC, parked in `WAKE` by `main`.
fn wake_stream() -> impl iced::futures::Stream<Item = Message> {
    iced::stream::channel(16, async |mut output| {
        use iced::futures::{SinkExt, StreamExt};

        let Some(rx) = WAKE.lock().ok().and_then(|mut slot| slot.take()) else {
            return;
        };
        let (tx, mut arx) = iced::futures::channel::mpsc::unbounded();
        std::thread::Builder::new()
            .name("copycopy-wake".into())
            .spawn(move || {
                while let Ok(wake) = rx.recv() {
                    if tx.unbounded_send(wake).is_err() {
                        return;
                    }
                }
            })
            .expect("wake thread");

        while let Some(wake) = arx.next().await {
            if output.send(Message::Wake(wake)).await.is_err() {
                return;
            }
        }
    })
}

/// Who is in front, each time that changes, and once a minute so an answer left
/// on the clipboard is still forgotten. Only while there is one to follow.
///
/// A thread rather than a timer: each message redraws, and this looks often
/// enough to be ahead of a paste that follows a switch.
fn front_stream() -> impl iced::futures::Stream<Item = Message> {
    let (tx, rx) = iced::futures::channel::mpsc::unbounded();
    std::thread::spawn(move || {
        let (mut last, mut told) = (None, None::<Instant>);
        while !tx.is_closed() {
            let front = copycopy_platform::front_app();
            if front != last || told.is_none_or(|t| t.elapsed() >= Duration::from_secs(60)) {
                last.clone_from(&front);
                told = Some(Instant::now());
                if tx.unbounded_send(Message::Front(front)).is_err() {
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    });
    rx
}

/// How often a running resident asks for a new release.
const UPDATE_EVERY: Duration = Duration::from_secs(24 * 3600);

/// Runs a blocking call on its own thread, for `Task::perform`: the update
/// check and download wait on `curl`, and must not stall the event loop.
fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> impl std::future::Future<Output = Option<T>> {
    let (tx, rx) = iced::futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    async { rx.await.ok() }
}

fn subscription(state: &State) -> Subscription<Message> {
    let mut subs = vec![
        // `keyboard::listen()` only sees events the widgets ignored. The
        // search field has focus and captures Escape, so the window would not
        // close on the first press.
        iced::event::listen_with(|event, _status, _window| match event {
            iced::Event::Keyboard(event) => Some(Message::Key(event)),
            _ => None,
        }),
        window::events().map(|(id, event)| Message::WindowEvent(id, event)),
        Subscription::run(clipboard_stream),
        Subscription::run(wake_stream),
    ];
    if state.fade_out.is_animating(Instant::now()) {
        subs.push(window::frames().map(|_| Message::Redraw));
    }
    if state.answer.is_some() {
        subs.push(Subscription::run(front_stream));
    }
    if state.doomed.is_some() {
        subs.push(iced::time::every(Duration::from_millis(500)).map(|_| Message::Forget));
    }
    if state.config.check_updates && state.update.is_none() {
        subs.push(iced::time::every(UPDATE_EVERY).map(|_| Message::CheckUpdate));
    }
    if state.shot_path.is_some() && !state.shot_done {
        subs.push(iced::time::every(Duration::from_millis(300)).map(|_| Message::Shot));
    }
    Subscription::batch(subs)
}

/// The taskbar's icon, which iced leaves unset on Windows: see
/// `icon::set_taskbar`.
#[cfg(target_os = "windows")]
fn taskbar_icon(id: window::Id) -> Task<Message> {
    window::run(id, icon::set_taskbar).discard()
}

#[cfg(not(target_os = "windows"))]
fn taskbar_icon(_: window::Id) -> Task<Message> {
    Task::none()
}

/// Drives the defaults of the widgets iced styles itself — the caret and the
/// text selection of the search field — so they follow the palette too.
fn theme_of(state: &State, _window: window::Id) -> Theme {
    if state.palette().light {
        Theme::Light
    } else {
        Theme::Dark
    }
}

fn root_style(state: &State, _theme: &Theme) -> iced::theme::Style {
    theme::root(state.palette(), state.config.rounded)
}

fn title(_state: &State, _window: window::Id) -> String {
    "copycopy".to_string()
}

fn seed_demo(history: &mut History) {
    // This is also what the README screenshots show, so it reads as a real
    // day of copying — while still putting the hard cases on screen: CJK,
    // right-to-left, ZWJ emoji and skin tones, and code with every token kind.
    const SEED: &[(&str, &str)] = &[
        // Pinned below, so it opens selected: comment, link inside it,
        // string, number, keyword, and a lifetime that must *not* read as a string.
        (
            "// https://doc.rust-lang.org/std\n\
             fn ok<'a>(s: &'a str) -> bool {\n\
             \x20   let max = 42;\n\
             \x20   s.len() < max && s != \"copy\"\n\
             }",
            "zed",
        ),
        ("Shipped! 🚀 v0.2 is out — thanks everyone 🎉🙌", "slack"),
        (
            "明日の打ち合わせは10時からです。資料は共有フォルダにあります 📎",
            "line",
        ),
        (
            "Hello · こんにちは · 안녕하세요 · 你好 · مرحبا · שלום · Bonjour 👋",
            "notes",
        ),
        ("https://github.com/te-o-o-o/copycopy", "firefox"),
        ("ssh deploy@staging.example.com -p 2222", "terminal"),
        (
            "SELECT name, count(*) AS clips\nFROM history\nGROUP BY name\nORDER BY clips DESC;",
            "dbeaver",
        ),
        (
            "👩🏽‍💻 🧑🏿‍🚀 👨‍👩‍👧‍👦 🏳️‍🌈 — skin tones and families stay in one piece",
            "discord",
        ),
        (
            "def greet(name: str) -> str:\n    return f\"Hello, {name}!\"",
            "vscode",
        ),
        ("cargo build --release -p copycopy", "terminal"),
        (
            "Buy oat milk, coffee beans ☕ and a new keyboard ⌨️",
            "notes",
        ),
        (
            "{\n  \"theme\": \"dark\",\n  \"hotkey\": \"Cmd+Shift+V\"\n}",
            "vscode",
        ),
        // Something to mask on paste, so the highlight and the footer show.
        (
            "DATABASE_URL=postgres://app:hunter2hunter@db.internal/app\n\
             ALERTS_TO=ops@example.com",
            "terminal",
        ),
    ];
    for (text, source) in SEED.iter().rev() {
        history.push(ClipEvent::Text((*text).to_string()), (*source).to_string());
    }
    // One pinned entry, so the demo exercises the marker. The code one: it
    // stays on top, opens selected, and fills the preview with colours.
    history.toggle_pin(0);
}

/// Console mode: checks capture without depending on the interface. It does
/// not claim the socket, so it can run alongside a resident.
fn headless(seconds: Option<u64>) {
    let backend = std::env::args()
        .position(|a| a == "--backend")
        .and_then(|i| std::env::args().nth(i + 1));
    let watcher = match copycopy_platform::start(backend.as_deref()) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("capture unavailable: {e}");
            return;
        }
    };
    println!("capture running, backend: {}", watcher.kind.label());
    println!("copy something, Ctrl-C to stop\n");

    let mut history = History::new(CAPACITY);
    let deadline = seconds.map(|s| Instant::now() + Duration::from_secs(s));

    loop {
        let timeout = match deadline {
            Some(d) => match d.checked_duration_since(Instant::now()) {
                Some(left) => left,
                None => break,
            },
            None => Duration::from_secs(3600),
        };
        match watcher.rx.recv_timeout(timeout) {
            Ok(capture) => {
                let source = if capture.source.is_empty() {
                    "—".to_string()
                } else {
                    capture.source.clone()
                };
                let fresh = history.push(capture.event, capture.source);
                let item = history.get(0).expect("entry just inserted");
                println!(
                    "[{}] {:<5} {:<14} {}",
                    if fresh { "NEW" } else { "DUP" },
                    format!("{:?}", item.kind),
                    source,
                    item.preview.chars().take(90).collect::<String>()
                );
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    println!("\n{} entries kept", history.len());
}

fn main() -> iced::Result {
    // First, before anything prints.
    console::prepare();
    let _ = BOOT.set(Instant::now());
    let argv: Vec<String> = std::env::args().collect();

    if argv.iter().any(|a| a == "--headless") {
        let seconds = argv
            .iter()
            .position(|a| a == "--for")
            .and_then(|i| argv.get(i + 1))
            .and_then(|v| v.parse().ok());
        headless(seconds);
        return Ok(());
    }

    // Before claiming the pipe: this writes a system entry and exits, it never
    // becomes a resident. An installer turns it on, an uninstaller must be able
    // to turn it off with no window and no running copy.
    if let Some(on) = argv
        .iter()
        .position(|a| a == "--autostart")
        .and_then(|i| argv.get(i + 1))
        .and_then(|v| match v.as_str() {
            "on" | "true" => Some(true),
            "off" | "false" => Some(false),
            _ => None,
        })
    {
        match autostart::set(on) {
            Ok(()) => {
                let mut config = Config::load();
                config.autostart = on;
                config.save();
                println!("autostart: {}", if on { "on" } else { "off" });
            }
            Err(e) => eprintln!("autostart: {e}"),
        }
        return Ok(());
    }

    let wants_quit = argv.iter().any(|a| a == "--quit");
    let wants_show = argv.iter().any(|a| a == "--show");

    // Single instance. When a resident is already running, this process is
    // just a remote control: it forwards the command and exits.
    let listener = match ipc::claim() {
        Ok(ipc::Claim::Primary(listener)) => Some(listener),
        Ok(ipc::Claim::AlreadyRunning) => {
            let command = if wants_quit { ipc::QUIT } else { ipc::SHOW };
            match ipc::send(command) {
                Ok(reply) => println!("copycopy already running, {command}: {reply}"),
                Err(e) => eprintln!("the resident does not answer: {e}"),
            }
            return Ok(());
        }
        Err(e) => {
            eprintln!("IPC unavailable ({e}), `--show` will not work");
            None
        }
    };
    if wants_quit && listener.is_some() {
        println!("no resident to stop");
        return Ok(());
    }
    if wants_show {
        println!("no resident: starting with the window open");
    }

    let (wake_tx, wake_rx) = std::sync::mpsc::channel();
    *WAKE.lock().expect("wake") = Some(wake_rx);
    let _ = WAKER.set(wake_tx.clone());

    if let Some(listener) = listener {
        let tx = wake_tx.clone();
        ipc::spawn_server(listener, move |command| {
            let _ = tx.send(Wake::Command(command));
        });
    }
    hotkey::spawn_bridge(move || {
        let _ = wake_tx.send(Wake::Hotkey);
    });

    let mut app = iced::daemon(boot, update, view::view)
        .subscription(subscription)
        .theme(theme_of)
        .style(root_style)
        .title(title)
        .default_font(theme::SANS);

    for font in fonts::GEIST {
        app = app.font(font);
    }
    let extra = fonts::extra();
    if !extra.is_empty() {
        println!("fonts: {} fallback file(s)", extra.len());
    }
    for font in extra {
        app = app.font(font);
    }
    let result = app.run();
    // Written as soon as the event loop hands back: if the process then lingers,
    // the log shows the wait is in tearing things down, not in the loop.
    eprintln!("resident stopped");
    result
}

#[cfg(test)]
mod tests {
    /// An entry copied from the editor untouched must not count as edited, or
    /// every such copy would land in the history a second time.
    #[test]
    fn the_editor_gives_back_the_text_it_was_given() {
        for text in [
            "",
            "one line",
            "a\nb",
            "a\nb\n",
            "a\r\nb\r\n",
            "\n\n",
            "tab\tand émoji 🎉",
        ] {
            let content = iced::widget::text_editor::Content::<iced::Renderer>::with_text(text);
            assert_eq!(content.text(), text, "{text:?}");
        }
    }

    use super::*;

    #[test]
    fn pinned_entries_float_to_the_top() {
        let mut history = History::new(10);
        for name in ["a", "b", "c", "d"] {
            history.push(ClipEvent::Text(name.into()), "test".into());
        }
        // Newest first at this point: d, c, b, a.
        history.toggle_pin(3); // "a", the oldest
        history.toggle_pin(1); // "c"

        let mut items: Vec<ClipItem> = history.items().iter().cloned().collect();
        pinned_first(&mut items);

        let order: Vec<&str> = items.iter().map(|it| it.preview.as_str()).collect();
        assert_eq!(
            order,
            ["c", "a", "d", "b"],
            "pinned first, recency kept inside each group"
        );
    }

    #[test]
    fn search_hits_cover_the_fragment_or_the_subsequence() {
        let paint = |title: &str, query: &str| -> Vec<String> {
            hits(title, query)
                .into_iter()
                .map(|r| title[r].to_string())
                .collect()
        };
        // Whole and case-blind, past a multi-byte character.
        assert_eq!(paint("Hé SSH deploy", "ssh"), ["SSH"]);
        // Scattered letters, neighbours merged into one stretch.
        assert_eq!(paint("cargo build", "cab"), ["ca", "b"]);
        assert!(paint("cargo", "xyz").is_empty());
    }

    /// Three entries, c b a from the top, in a database of their own. Nothing
    /// here may save the settings or write to the clipboard: both are real.
    fn scratch(name: &str) -> State {
        let dir = std::env::temp_dir().join(format!("copycopy-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Store::open(&dir).expect("database");
        let mut history = History::new(CAPACITY);
        for text in ["a", "b", "c"] {
            history.push(ClipEvent::Text(text.into()), "test".into());
            store.insert(&history.items()[0]).expect("insert");
        }
        let args = Args {
            open: false,
            demo: true,
            query: String::new(),
            screenshot: None,
            seconds: 0,
            scroll: None,
            settings: None,
            select: None,
            filter: None,
        };
        first_state(
            args,
            Config::default(),
            history,
            Some(store),
            Some(dir),
            hotkey::Hotkeys::none(),
        )
    }

    fn shown(state: &State) -> Vec<&str> {
        state.visible.iter().map(|it| it.preview.as_str()).collect()
    }

    fn stored(state: &State) -> usize {
        state.store.as_ref().expect("store").count().expect("count")
    }

    #[test]
    fn a_deletion_can_be_undone_until_its_time_is_up() {
        let mut state = scratch("undo");
        let _ = update(&mut state, Message::Hover(1));
        state.select(1);
        let _ = update(&mut state, Message::Delete);
        assert_eq!(shown(&state), ["c", "a"]);
        assert_eq!((stored(&state), state.counts.all), (3, 2));
        // Too early to be final.
        let _ = update(&mut state, Message::Forget);
        let _ = update(&mut state, Message::Undo);
        assert_eq!(shown(&state), ["c", "b", "a"]);
        assert_eq!(state.selected, 1);

        // A second deletion settles the first.
        let _ = update(&mut state, Message::Delete);
        let _ = update(&mut state, Message::Delete);
        assert_eq!((shown(&state), stored(&state)), (vec!["c"], 2));
        state.doomed.as_mut().expect("pending").at -= UNDO;
        let _ = update(&mut state, Message::Forget);
        assert!(state.doomed.is_none());
        assert_eq!((shown(&state), stored(&state)), (vec!["c"], 1));
    }

    #[test]
    fn copying_a_deleted_entry_again_keeps_it() {
        let mut state = scratch("again");
        state.select(1);
        let _ = update(&mut state, Message::Delete);
        state.record(ClipEvent::Text("b".into()), "test".into());
        assert_eq!(shown(&state), ["b", "c", "a"]);
        state.forget_doomed();
        assert_eq!(stored(&state), 3);
    }

    #[test]
    fn a_click_selects_and_leaves_the_settings() {
        let mut state = scratch("click");
        let _ = update(&mut state, Message::Hover(2));
        assert_eq!(state.selected, 0);
        let _ = update(&mut state, Message::ToggleSettings);
        let _ = update(&mut state, Message::Select(2));
        assert_eq!((state.selected, state.settings_open), (2, false));
        assert!(state.copied.is_none());
    }

    #[test]
    fn the_window_keeps_the_size_it_was_given() {
        let mut state = scratch("size");
        assert_eq!(state.window_size(), WINDOW_SIZE.into());
        // Also when it is resized with the settings open.
        let _ = update(&mut state, Message::ToggleSettings);
        for (given, kept) in [
            ((1000.0, 600.0), (1000.0, 600.0)),
            ((500.0, 200.0), MIN_SIZE),
        ] {
            let event = window::Event::Resized(given.into());
            let _ = update(
                &mut state,
                Message::WindowEvent(window::Id::unique(), event),
            );
            assert_eq!(state.window_size(), kept.into());
        }
    }

    #[test]
    fn only_a_lone_digit_in_an_empty_search_names_a_row() {
        assert_eq!(numbered("", "1"), Some(0));
        assert_eq!(numbered("", "6"), Some(5));
        for (before, after) in [("", "7"), ("", "0"), ("", "12"), ("v", "v1"), ("12", "1")] {
            assert_eq!(numbered(before, after), None, "{before:?} → {after:?}");
        }
    }

    #[test]
    fn an_answer_shows_its_values_only_away_from_an_ai() {
        let from = ["Google Chrome".to_string(), "chrome".to_string()];
        let may = |front| Answer::may_show(&from, front);
        assert!(may(Some("Zed")));
        assert!(!may(Some("Google Chrome")), "where it came from");
        assert!(!may(Some("Chrome")), "under its other name");
        assert!(!may(Some("Claude")), "another AI");
        assert!(!may(None), "unknown, or copycopy itself");
    }

    #[test]
    fn a_masked_link_still_opens_the_original() {
        let text = "a@b.com https://app:hunter2hunter@db.io/x then https://a.io";
        let (body, placeholders, links) = masked_body(text, (true, true));
        assert_eq!(
            body,
            "[email] https://app:[secret]@db.io/x then https://a.io"
        );
        let shown: Vec<&str> = placeholders.iter().map(|r| &body[r.clone()]).collect();
        assert_eq!(shown, ["[email]", "[secret]"]);
        let links: Vec<(&str, &str)> = (links.iter())
            .map(|(r, to)| (&body[r.clone()], to.as_str()))
            .collect();
        assert_eq!(
            links,
            [
                (
                    "https://app:[secret]@db.io/x",
                    "https://app:hunter2hunter@db.io/x"
                ),
                ("https://a.io", "https://a.io"),
            ]
        );
    }

    #[test]
    fn the_newest_entry_is_found_below_the_pins() {
        let mut history = History::new(10);
        for name in ["a", "b", "c"] {
            history.push(ClipEvent::Text(name.into()), "test".into());
        }
        history.toggle_pin(2); // "a", the oldest
        let mut items: Vec<ClipItem> = history.items().iter().cloned().collect();
        pinned_first(&mut items);
        assert_eq!(items[newest(&items)].preview, "c");

        // Same second for all, as read back from the database: the pin on
        // top must not win the tie.
        let at = items[0].at;
        for it in &mut items {
            it.at = at;
        }
        assert_eq!(items[newest(&items)].preview, "c");
    }
}
