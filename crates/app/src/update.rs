//! New versions, from the GitHub releases.
//!
//! Every system learns that a newer release exists. Only macOS installs it:
//! there, the trust comes from the release signature (macseal-builder, one key
//! for every version), and a download that does not satisfy the installed
//! app's designated requirement is thrown away. Windows and Linux have no
//! signature to check against, so they only point at the release page; an
//! updater there would install whatever GitHub served.
//!
//! Everything goes through `curl`, which ships with macOS, with Windows 10 and
//! later, and with nearly every Linux desktop. No HTTP crate, no JSON: the
//! version is read from where `/releases/latest` redirects, which also keeps
//! clear of the API's rate limit. A file `curl` downloads carries no
//! quarantine flag, so macOS shows no Gatekeeper dialog and keeps the
//! Accessibility grant (verified with wrkspaces, macOS 27.2.1).

use std::process::Command;

pub const RELEASES: &str = "https://github.com/te-o-o-o/copycopy/releases";

/// The latest release's version, `None` when offline, rate-limited or when
/// `curl` is missing. Blocking: run it off the event loop.
pub fn latest() -> Option<String> {
    let out = command("curl")
        .args(["-fsSI", "--proto", "=https", "--max-time", "20"])
        .arg(format!("{RELEASES}/latest"))
        .output()
        .ok()?;
    version_from_headers(&String::from_utf8_lossy(&out.stdout))
}

/// `location: …/releases/tag/v0.7.2` → `0.7.2`.
fn version_from_headers(headers: &str) -> Option<String> {
    let location = headers.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim()
            .eq_ignore_ascii_case("location")
            .then(|| value.trim())
    })?;
    let tag = location.rsplit_once("/tag/")?.1;
    let version = tag.strip_prefix('v').unwrap_or(tag);
    (!version.is_empty() && version.split('.').all(|n| n.parse::<u32>().is_ok()))
        .then(|| version.to_string())
}

/// Numeric comparison, so 0.7.10 is newer than 0.7.9.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    let parse = |v: &str| {
        v.split('.')
            .map(|n| n.parse::<u32>().unwrap_or(0))
            .collect::<Vec<_>>()
    };
    parse(candidate) > parse(current)
}

/// A GUI-subsystem program that starts a console tool on Windows flashes a
/// console window, unless told not to.
fn command(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Whether this copy can replace itself. Off when it is not a bundle (`cargo
/// run`), when its signature is ad hoc — its requirement is its own cdhash,
/// which no other build can satisfy, so the `target/release` builds never
/// update themselves — and when macOS runs a read-only copy of it (App
/// Translocation, from the disk image or from Downloads).
#[cfg(target_os = "macos")]
pub fn installable() -> bool {
    mac::target().is_some()
}

#[cfg(not(target_os = "macos"))]
pub fn installable() -> bool {
    false
}

/// Downloads `version`, checks it, and starts the swap that runs once this
/// process has ended. On `Ok` the caller must quit. Blocking.
#[cfg(target_os = "macos")]
pub fn install(version: &str) -> Result<(), String> {
    mac::install(version)
}

#[cfg(not(target_os = "macos"))]
pub fn install(_version: &str) -> Result<(), String> {
    Err("not on this system".into())
}

#[cfg(target_os = "macos")]
mod mac {
    use std::os::unix::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::sync::OnceLock;

    use super::command;

    const ASSET: &str = "copycopy-macos-universal.zip";

    pub struct Target {
        bundle: PathBuf,
        identifier: String,
        requirement: String,
    }

    /// Worked out once: `codesign -d` is a process launch, and the view asks.
    pub fn target() -> Option<&'static Target> {
        static TARGET: OnceLock<Option<Target>> = OnceLock::new();
        TARGET.get_or_init(find).as_ref()
    }

    fn find() -> Option<Target> {
        let exe = std::env::current_exe().ok()?;
        let bundle = exe.ancestors().nth(3)?.to_path_buf(); // copycopy.app/Contents/MacOS/copycopy
        if bundle.extension()? != "app" || bundle.to_string_lossy().contains("/AppTranslocation/") {
            return None;
        }
        let parent = bundle.parent()?;
        // Not `metadata().permissions()`: that only reads the mode bits.
        let probe = parent.join(format!(".copycopy-write-{}", std::process::id()));
        std::fs::write(&probe, b"").ok()?;
        let _ = std::fs::remove_file(&probe);

        // codesign -d prints the requirement on stdout, the rest on stderr.
        let out = command("/usr/bin/codesign")
            .arg("-d")
            .arg("-r-")
            .arg(&bundle)
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let requirement = text
            .lines()
            .find_map(|l| l.strip_prefix("designated => "))?;
        if requirement.contains("cdhash") {
            return None;
        }
        Some(Target {
            identifier: plist_value(&bundle, "CFBundleIdentifier")?,
            requirement: requirement.to_string(),
            bundle,
        })
    }

    fn plist_value(bundle: &Path, key: &str) -> Option<String> {
        let out = command("/usr/bin/plutil")
            .args(["-extract", key, "raw", "-o", "-"])
            .arg(bundle.join("Contents/Info.plist"))
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    fn run(cmd: &mut std::process::Command, what: &str) -> Result<(), String> {
        match cmd.status() {
            Ok(s) if s.success() => Ok(()),
            _ => Err(what.to_string()),
        }
    }

    pub fn install(version: &str) -> Result<(), String> {
        let target = target().ok_or("this copy cannot replace itself")?;
        let dir = std::env::temp_dir().join(format!("copycopy-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let result = unpack(target, version, &dir).and_then(|app| swap(target, &app, &dir));
        if result.is_err() {
            let _ = std::fs::remove_dir_all(&dir);
        }
        result
    }

    fn unpack(target: &Target, version: &str, dir: &Path) -> Result<PathBuf, String> {
        let zip = dir.join(ASSET);
        // The tag, not `latest`: a release published since the check must not
        // slip in under the version the user agreed to.
        run(
            command("/usr/bin/curl")
                .args(["-fsSL", "--proto", "=https", "--max-time", "300", "-o"])
                .arg(&zip)
                .arg(format!("{}/download/v{version}/{ASSET}", super::RELEASES)),
            "the download failed",
        )?;
        run(
            command("/usr/bin/ditto")
                .args(["-x", "-k"])
                .arg(&zip)
                .arg(dir),
            "the archive is damaged",
        )?;
        let app = dir.join("copycopy.app");
        if plist_value(&app, "CFBundleIdentifier").as_deref() != Some(&target.identifier)
            || plist_value(&app, "CFBundleShortVersionString").as_deref() != Some(version)
        {
            return Err(format!("the download is not copycopy {version}"));
        }
        // The check that matters: signed with the same key as the installed
        // app. `-R` takes "=requirement" for text, a file path otherwise.
        run(
            command("/usr/bin/codesign")
                .args(["--verify", "--deep", "--strict", "-R"])
                .arg(format!("={}", target.requirement))
                .arg(&app),
            "the download is not signed like the installed app",
        )?;
        Ok(app)
    }

    /// Waits for this process to end, keeps the old bundle until the new one
    /// is in place, and puts it back if the copy fails: the app is never lost.
    /// The unpacked copy goes on every way out.
    fn swap(target: &Target, app: &Path, dir: &Path) -> Result<(), String> {
        const SCRIPT: &str = r#"
            trap 'rm -rf "$4"' EXIT
            while kill -0 "$3" 2>/dev/null; do sleep 0.2; done
            old="$2.old-$$"
            mv "$2" "$old" || exit 1
            if ditto "$1" "$2"; then rm -rf "$old"; else rm -rf "$2"; mv "$old" "$2"; fi
            open "$2"
        "#;
        command("/bin/sh")
            .args(["-c", SCRIPT, "sh"])
            .arg(app)
            .arg(&target.bundle)
            .arg(std::process::id().to_string())
            .arg(dir)
            // Its own group: started at login, this process is a launchd job,
            // and launchd kills the rest of a job's group when the job ends.
            // The script died there, before the swap.
            .process_group(0)
            .spawn()
            .map(drop)
            .map_err(|e| e.to_string())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Run by hand, as a launchd job: the swap has to outlive the process
        /// that started it, and only launchd kills what a job leaves behind.
        /// `SWAP_DIR` holds `old.app` and `new/copycopy.app`.
        #[test]
        #[ignore = "needs launchd, see the comment"]
        fn swap_from_a_launchd_job() {
            let root = PathBuf::from(std::env::var("SWAP_DIR").unwrap());
            let target = Target {
                bundle: root.join("old.app"),
                identifier: String::new(),
                requirement: String::new(),
            };
            let dir = root.join("new");
            swap(&target, &dir.join("copycopy.app"), &dir).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_version_from_the_redirect() {
        let headers = "HTTP/2 302 \r\nserver: github.com\r\nLocation: https://github.com/te-o-o-o/copycopy/releases/tag/v0.7.2\r\n\r\n";
        assert_eq!(version_from_headers(headers).as_deref(), Some("0.7.2"));
        // No release yet: GitHub answers with the releases page, no tag.
        assert_eq!(
            version_from_headers("location: https://github.com/te-o-o-o/copycopy/releases\r\n"),
            None
        );
        assert_eq!(
            version_from_headers("location: https://x/releases/tag/nightly\r\n"),
            None
        );
        assert_eq!(version_from_headers("HTTP/2 404\r\n"), None);
    }

    #[test]
    fn compares_versions_as_numbers() {
        assert!(is_newer("0.7.10", "0.7.9"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("0.7.1", "0.7.1"));
        assert!(!is_newer("0.7.0", "0.7.1"));
    }
}
