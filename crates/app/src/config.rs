//! Configuration: a deliberately minimal `key = value` file.
//!
//! No TOML and no serde for now — five keys do not justify the dependency nor
//! the compile time. To be replaced the day the configuration becomes
//! structured.

use std::path::{Path, PathBuf};

pub const DEFAULT_HOTKEY: &str = if cfg!(target_os = "macos") {
    "Cmd+Shift+V"
} else {
    "Ctrl+Alt+V"
};

#[derive(Debug, Clone)]
pub struct Config {
    /// Global shortcut that opens the window, e.g. "Ctrl+Alt+V".
    pub hotkey: String,
    /// Remembered size. Always reliable: every system reports it.
    pub size: Option<(f32, f32)>,
    /// Remembered position, deliberately kept apart from the size: some
    /// environments (WSLg) never report a real position and would return 0,0,
    /// which would open the window in a corner instead of centred. It is only
    /// written once an actual move has been observed.
    pub position: Option<(f32, f32)>,
    /// Picked in the settings.
    pub theme: crate::theme::Mode,
    /// Paste the copied entry into the application that had the focus.
    /// Off by default: simulating keystrokes in another application is
    /// something to ask for, never to discover.
    pub auto_paste: bool,
    /// Start with the session. Off by default: a program that installs itself
    /// into someone's login is a program that asked first.
    pub autostart: bool,
    /// Mask email addresses and secrets in what copycopy copies back. On by
    /// default: a pasted key ends up in a chat or a ticket before anyone looks.
    pub hide_emails: bool,
    pub hide_secrets: bool,
    /// The same for what is copied anywhere else, with an ordinary copy: the
    /// clipboard itself is rewritten. On by default; means nothing with both
    /// of the above off.
    pub hide_copies: bool,
    /// Rounded window corners. They need a transparent window, which every
    /// compositing desktop blends correctly — Windows DWM, Wayland, X11 with a
    /// compositor. An X11 session running without one has nothing to blend
    /// against and paints the corners black; `corners = square` is the way out
    /// there, and the only reason this is a setting rather than a constant.
    pub rounded: bool,
    /// Interface language. Unset is English, whatever the system speaks:
    /// French is a choice made in the settings.
    pub language: Option<crate::locale::Locale>,
    /// Ask GitHub once a day whether a newer release exists. On by default,
    /// and the only request copycopy makes: it sends nothing but the request
    /// itself, and one switch in the settings turns it off.
    pub check_updates: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            hotkey: DEFAULT_HOTKEY.to_string(),
            size: None,
            position: None,
            theme: crate::theme::Mode::Dark,
            auto_paste: false,
            autostart: false,
            hide_emails: true,
            hide_secrets: true,
            hide_copies: true,
            rounded: true,
            language: None,
            check_updates: true,
        }
    }
}

const FILE: &str = "copycopy.conf";

/// Where everything lives: configuration, database, images.
///
/// **Portable mode**: if a configuration file sits next to the executable, that
/// directory is used for all of it — drop the binary on a USB stick, create an
/// empty `copycopy.conf` beside it, and nothing touches the host machine.
/// Otherwise the usual per-user directories apply.
pub fn base_dir() -> Option<PathBuf> {
    if let Some(beside) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        if beside.join(FILE).exists() {
            return Some(beside);
        }
    }
    directories::ProjectDirs::from("", "", "copycopy").map(|d| d.config_dir().to_path_buf())
}

pub fn path() -> Option<PathBuf> {
    base_dir().map(|dir| dir.join(FILE))
}

impl Config {
    /// Loads the configuration, or returns the defaults. An unknown key or an
    /// unreadable line is ignored: a damaged file must never stop the
    /// application from starting.
    pub fn load() -> Self {
        let mut config = Self::default();
        let Some(path) = path() else {
            return config;
        };
        let Ok(text) = std::fs::read_to_string(&path) else {
            return config;
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim().trim_matches('"');
            match key.trim() {
                "hotkey" if !value.is_empty() => config.hotkey = value.to_string(),
                // Not `size`, which older versions wrote for a window twice as
                // tall: read here, it would open the menu at that size.
                "menu_size" => {
                    config.size = parse_pair(value).filter(|(w, h)| *w >= 320.0 && *h >= 200.0)
                }
                "position" => config.position = parse_pair(value),
                "theme" => config.theme = crate::theme::Mode::parse(value).unwrap_or(config.theme),
                "auto_paste" => config.auto_paste = truthy(value),
                "autostart" => config.autostart = truthy(value),
                "hide_emails" => config.hide_emails = truthy(value),
                "hide_secrets" => config.hide_secrets = truthy(value),
                "hide_copies" => config.hide_copies = truthy(value),
                // Anything but "square" keeps the rounded default: a typo must
                // not silently square the window.
                "corners" => config.rounded = !value.eq_ignore_ascii_case("square"),
                "language" => config.language = crate::locale::Locale::parse(value),
                "check_updates" => config.check_updates = truthy(value),
                _ => {}
            }
        }
        config
    }

    /// Writes the file when it does not exist yet, so the user has something
    /// to edit rather than a blank page.
    pub fn write_default_if_missing(&self) -> Option<PathBuf> {
        let path = path()?;
        if path.exists() {
            return Some(path);
        }
        self.save();
        Some(path)
    }

    /// Rewrites the whole file. Losing the configuration is never a reason to
    /// fail anything, so errors are ignored.
    pub fn save(&self) {
        let Some(path) = path() else { return };
        let Some(parent) = path.parent() else { return };
        if std::fs::create_dir_all(parent).is_err() {
            return;
        }
        let mut body = String::from(
            "# copycopy configuration\n\
             # Global shortcut that opens the window.\n\
             # Modifiers: Ctrl, Alt, Shift, Super (or Cmd).\n",
        );
        body.push_str(&format!("hotkey = \"{}\"\n", self.hotkey));
        if let Some((w, h)) = self.size {
            body.push_str("# Remembered size: width,height\n");
            body.push_str(&format!("menu_size = {w:.0},{h:.0}\n"));
        }
        if let Some((x, y)) = self.position {
            body.push_str("# Remembered position: x,y\n");
            body.push_str(&format!("position = {x:.0},{y:.0}\n"));
        }
        body.push_str("# Theme: dark, light, minuit, lavande, clinique-dark or clinique-light\n");
        body.push_str(&format!("theme = {}\n", self.theme.name()));
        body.push_str("# Paste into the previous application after a copy: true or false\n");
        body.push_str(&format!("auto_paste = {}\n", self.auto_paste));
        body.push_str("# Start copycopy with the session: true or false\n");
        body.push_str(&format!("autostart = {}\n", self.autostart));
        body.push_str(
            "# Mask email addresses and secrets in what copycopy copies: true or false\n",
        );
        body.push_str(&format!("hide_emails = {}\n", self.hide_emails));
        body.push_str(&format!("hide_secrets = {}\n", self.hide_secrets));
        body.push_str("# Mask them in ordinary copies too, not only through copycopy\n");
        body.push_str(&format!("hide_copies = {}\n", self.hide_copies));
        body.push_str(
            "# Window corners: round or square.\n\
             # \"square\" if your X11 session runs without a compositor: rounded\n\
             # corners would show black there, with nothing to blend into.\n",
        );
        body.push_str(&format!(
            "corners = {}\n",
            if self.rounded { "round" } else { "square" }
        ));
        body.push_str("# Check GitHub once a day for a new version: true or false\n");
        body.push_str(&format!("check_updates = {}\n", self.check_updates));
        if let Some(language) = self.language {
            body.push_str("# Interface language: fr or en. Unset is English.\n");
            body.push_str(&format!("language = {}\n", language.code()));
        }
        let _ = std::fs::write(&path, body);
    }
}

/// A switch is on when it says so in any of the spellings someone editing the
/// file by hand would reach for. Anything else is off.
fn truthy(value: &str) -> bool {
    matches!(
        value.to_ascii_lowercase().as_str(),
        "true" | "yes" | "on" | "1"
    )
}

fn parse_pair(value: &str) -> Option<(f32, f32)> {
    let nums: Vec<f32> = value
        .split(',')
        .filter_map(|n| n.trim().parse::<f32>().ok())
        .collect();
    match nums.as_slice() {
        [a, b] => Some((*a, *b)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs() {
        assert_eq!(parse_pair("760, 520"), Some((760.0, 520.0)));
        assert_eq!(parse_pair("abc"), None);
        assert_eq!(parse_pair("1,2,3"), None);
    }

    #[test]
    fn switches_read_the_usual_spellings() {
        for on in ["true", "TRUE", "yes", "on", "1"] {
            assert!(truthy(on), "{on} should be on");
        }
        for off in ["false", "no", "off", "0", "", "peut-être"] {
            assert!(!truthy(off), "{off} should be off");
        }
    }
}
