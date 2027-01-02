# Changelog

## Unreleased

### Fixed

- A line of chained commands is recognised as code even when the first one is
  unknown (`mytool stop; git pull && cargo build`), and so are common macOS
  commands such as `osascript` and `ditto`. An entry already in the history
  keeps its category until it is deleted and copied again.

## 0.10.0 (2027-01-02)

### Added

- Emails and secrets are masked in every copy, made through copycopy or not: an
  ordinary copy and paste gives `[email-1]`, `[secret-2]`. On by default, with a
  switch in the settings; the history keeps the original.
- An AI answer that reuses these placeholders gets the real values back when
  pasted into another application, never in the one it was copied from. They are
  kept in memory only, for an hour.
- Shift+Enter copies an entry as it is, once.

### Changed

- Masked values are numbered: the same value keeps its number.
- Show and Mask, under the preview, take the theme's colour.
- Code is no longer taken for a secret (`token = next_token()`), nor a git
  remote for an email. A password made of letters only, after a lowercase key
  and without quotes, now goes through.

### Fixed

- macOS: a copy could be credited to the application used before.

## 0.9.2 (2027-01-02)

### Changed

- The default dark theme is softer: a misty blue-grey instead of near black, a
  sky blue accent, and no pure white text.
- Minuit is calmer: a blue-violet grey instead of deep indigo, and a peach
  accent instead of bright coral.

## 0.9.1 (2027-01-02)

### Fixed

- macOS: updating from the settings works when copycopy was started at login.
  It used to quit without installing anything, and did not come back. The fix
  is in the new version, so updating from 0.9.0 or earlier can still do it
  once: open copycopy again and click Install a second time.

## 0.9.0 (2027-01-02)

### Added

- The first six rows carry a number: press it in the empty search to copy that
  row.
- A deletion can be undone for six seconds, or until the window closes.
- Links show their site first, with a button to open them.

### Changed

- A new, calmer window: a small menu with the preview beside it. It opens at a
  new, smaller size; the one you had set is not carried over.
- The window closes as soon as an entry is copied.
- The list and the preview show a text as it will be pasted, `[email]` and
  `[secret]` included. Showing or masking them is one button under the preview.
- The logo has new colours: a coral "c" and a blue "c" on a pale sky tile.
- The settings are in four sections.
- The six themes have new colours. They are picked in the settings only: the
  moon/sun icon is gone, and so is the closing cross. Escape or a click outside
  closes the window.

## 0.8.0 (2026-12-23)

### Added

- copycopy tells you when a new version is out: the gear lights up and the
  settings name it. On macOS, *Install* downloads it, checks that it carries
  the same signature as the copy you run, and restarts into it. Windows and
  Linux open the release page. It is the one request copycopy makes, once a
  day, and a switch in the settings turns it off.
- The preview highlights what will be masked on paste, and counts it.

### Changed

- macOS releases are signed, always with the same key, so the Accessibility
  grant auto-paste needs survives updates. Coming from 0.7.0, remove copycopy
  from the Accessibility list and grant it one last time. The first launch
  still needs *Open Anyway*: the signature is not Apple's.
- A copy of several files shows `first.txt +2` in the list, with no French
  word in an English interface.

### Fixed

- macOS: memory no longer grows with every copied picture. A resident could
  reach 900 MB in two hours.
- macOS: dragging the window after closing it with Escape no longer makes it
  jump to put its corner under the pointer.
- The old selection fades out instead of sliding to the new one.

## 0.7.0 (2026-11-23)

### Added

- Edit a text entry before copying it: the Edit button above the preview, or
  `⌘E` / `Ctrl+E`. `⌘↩` / `Ctrl+Enter` copies the result, which is kept as a
  new entry; the original never changes. Up to 10,000 characters.
- Email addresses and secrets (API keys, tokens, passwords, private keys) are
  masked in what copycopy pastes, as `[email]` and `[secret]`. Two boxes under
  the preview, ticked by default; the preview still shows the entry as it is.
- More languages recognised, short snippets included, and the application a
  copy came from helps tell them apart.

### Changed

- The keyboard shortcuts moved from under the preview to the settings.

### Fixed

- macOS: after a copy, Escape or the close button, the focus goes back to the
  application you came from, auto-paste or not.
- Long file names wrap in the preview instead of being cut off.

## 0.6.0 (2026-10-22)

### Added

- English as well as French. English is the default, whatever the system
  speaks; French is chosen in the settings.

### Changed

- New default themes, light and dark: plain greys with one muted blue-green
  accent. Minuit, Lavande and Clinique stay available in the settings.
- Pinned rows are marked with an amber bar on their left edge instead of a
  tinted background, which made the list look busy.

### Fixed

- macOS: the window closes after a row is dragged out and dropped elsewhere,
  as on Windows. Dropped back onto copycopy, it stays open.

## 0.5.0 (2026-10-19)

### Added

- The search highlights what it matched in each row.

### Changed

- Escape clears the search first, if there is one, before closing the window.

### Fixed

- macOS: the disk image holds a link to Applications, so the app can be dragged
  into place instead of being run from the read-only image, where removing the
  quarantine failed.

## 0.4.0 (2026-10-19)

### Added

- Cleaning up the history, from the settings: everything, one type, or the
  file entries whose files are all gone. Pinned entries are always kept, and
  each cleanup asks for a second click before deleting anything.
- Pinned rows are tinted, so they stand apart from the latest copies.

### Changed

- The window opens on the newest entry rather than the top row, which pins
  may have taken.

### Fixed

- Windows: the executable carries the logo, so Explorer, the Start menu and
  shortcuts no longer show the generic icon.

## 0.3.0 (2026-10-18)

### Changed

- A new logo: an indigo tile with a coral "c" and a lilac "c", each over a
  faded copy of itself. It is the same in the window, the Dock, the taskbar and
  the installers.
- The light theme is now **Lavande**, a lilac-tinged white with a coral accent,
  built from the logo's colours. It replaces Surligneur.

## 0.2.0 (2026-10-18)

### Added

- A redesigned popup, with two new themes: **Minuit** (indigo, coral accent)
  and **Surligneur** (white, highlighter-yellow selection). The former
  **Clinique** pair stays available in the settings, and the moon/sun icon
  switches between the dark and light theme of the same pair.
- Each entry shows the application it was copied from: its real icon on macOS,
  a coloured square of its own everywhere else.
- Copying a file entry back puts the files themselves on the clipboard, not
  their paths: paste into Finder or Explorer to copy them, into a chat or a
  mail to attach them.
- File entries whose files were moved or deleted are marked "introuvable",
  and can no longer be dragged out.
- macOS: auto-paste into the application you came from.
- GIF files are previewed, and a single picture copied as a file is previewed
  as the picture.

### Fixed

- The application icon now shows in the Windows taskbar, the macOS Dock and
  Linux docks.
- macOS: dragging some file entries no longer crashes the application, and the
  dragged icon is always thumbnail-sized.
- macOS: files copied in Finder are stored as real paths instead of unusable
  `/.file/id=…` references, and keep their file instead of their icon.
- macOS: a stale socket left by a previous run no longer stops `--show` and the
  shortcut from reaching the running copy.
- The window opens centred when the screen it was last on is gone.

## 0.1.0 (2026-09-25)

First release.
