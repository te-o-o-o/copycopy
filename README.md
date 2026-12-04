<h1 align="center">copycopy</h1>

<p align="center">
  A clipboard manager that remembers everything you copy —<br>
  except your passwords. It's nosy, not evil.
</p>

<p align="center"><sub>v0.7.0 · Rust · Windows, Linux, macOS · MIT</sub></p>

<p align="center">
  <a href="#features">Features</a> ·
  <a href="#install">Install</a> ·
  <a href="#use">Use</a> ·
  <a href="#where-it-runs">Where it runs</a> ·
  <a href="#themes">Themes</a> ·
  <a href="docs/notes.md">Notes</a> ·
  <a href="README.fr.md">Français</a>
</p>

<table align="center">
  <tr>
    <td align="center"><img src="docs/themes/light.png" width="420" alt="copycopy, light theme: the history on the left, a pinned Rust snippet shown in colour on the right"><br><sub>Light</sub></td>
    <td align="center"><img src="docs/themes/dark.png" width="420" alt="copycopy, dark theme: the same history"><br><sub>Dark</sub></td>
  </tr>
</table>

<p align="center"><sub><a href="#themes">More themes</a></sub></p>

Text, code, links, images, files: a small resident keeps everything you copy,
and a shortcut brings it back. English, 日本語, emoji 🎉 and code all included.

## Features

- **Captures everything**: text, code, links, images and files — and, on
  Windows, macOS and X11, which app they came from.
- **Search by any fragment**, across the whole history, not just what is on
  screen.
- **Filters** by type — text, code, URL, images, files — with `Ctrl+1`…`6`.
- **Full preview**: code in colour, its language recognised from the snippet
  alone; pictures, including image files copied in Finder or Explorer.
- **Files go back as files**: paste them into a file manager, a chat or a
  mail, or drag them straight out of the list (Windows, macOS). Files that
  have since moved or gone are marked as such.
- **Pin** what you reuse, delete what you don't.
- **Auto-paste** (optional): the entry lands where your cursor was. Everywhere
  but Wayland.
- **Starts with your session** (optional), silently in the background.
- **Three pairs of light and dark themes**: plain greys with a muted
  blue-green accent by default, or
  Minuit and Lavande, or Clinique.
- **English or French**, English until you pick French in the settings.
- **Secrets are never stored**: whatever a password manager marks as
  confidential is dropped before it is written.
- **Emails and keys masked on copy**: what copycopy copies back carries
  `[email]` and `[secret]` instead. Two boxes under the preview, "Hide … on paste";
  the preview highlights what they will mask.
- **Edit before copying**: Edit (or `⌘E` / `Ctrl+E`) turns the preview into an
  editor; `⌘↩` / `Ctrl+Enter` copies the result, kept as a new entry.
- **Nothing leaves your machine**: no account, no cloud, no telemetry. The one
  request is a daily look at the latest version on GitHub, off in the settings.
- **Updates itself on macOS**: one click in the settings, checked against the
  release signature. Windows and Linux link to the new release.
- **Portable**: put a `copycopy.conf` next to the executable, and everything
  lives in that folder.
- **Fast**: 100 000 entries, still 59 fps.

## Install

Grab the package for your system from the [releases](../../releases):

| System | File |
|---|---|
| macOS | `copycopy-macos-universal.dmg` |
| Windows | `copycopy-windows-x86_64.exe`, or `…-portable.zip` |
| Linux | `copycopy-linux-x86_64.AppImage`, or the `.deb` |

No Apple or Microsoft signature, so the first launch gets a warning:

- **macOS**: `xattr -dr com.apple.quarantine /Applications/copycopy.app`, or
  try once, then *System Settings → Privacy & Security → Open Anyway*. The
  app carries its own stable signature, so the Accessibility grant survives
  updates.
- **Windows**: *More info* → *Run anyway*.

Or build from source. A Rust toolchain is all it takes:

```bash
cargo build --release -p copycopy && ./target/release/copycopy
```

## Use

| Key | Action |
|---|---|
| **`Cmd+Shift+V`** (macOS), **`Ctrl+Alt+V`** (elsewhere) | open the window |
| type | search |
| `Enter` | copy back and close |
| `Ctrl+B` | pin |
| `Esc` | close |

## Where it runs

| System | Status |
|---|---|
| Windows | in daily use |
| macOS | in daily use, on Apple Silicon |
| Linux X11 | run and tested |
| Linux Wayland | built by the CI, never run: bind a shortcut to `copycopy --show` in your compositor |

Why it is built the way it is, and what is verified where:
**[docs/notes.md](docs/notes.md)**.

## Themes

Three pairs, picked in the settings; the moon/sun icon switches between the
light and dark halves of a pair. The default pair is shown at the top.

<table align="center">
  <tr>
    <td align="center"><img src="docs/themes/lavande.png" width="420" alt="copycopy, Lavande theme"><br><sub>Lavande</sub></td>
    <td align="center"><img src="docs/themes/minuit.png" width="420" alt="copycopy, Minuit theme"><br><sub>Minuit</sub></td>
  </tr>
  <tr>
    <td align="center"><img src="docs/themes/clinique-light.png" width="420" alt="copycopy, Clinique light theme"><br><sub>Clinique, light</sub></td>
    <td align="center"><img src="docs/themes/clinique-dark.png" width="420" alt="copycopy, Clinique dark theme"><br><sub>Clinique, dark</sub></td>
  </tr>
</table>

## License

MIT, see [LICENSE](LICENSE).
