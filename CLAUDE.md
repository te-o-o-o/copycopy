# copycopy

A clipboard manager written in Rust. A resident process captures the clipboard
continuously and opens an iced popup on demand.

## Layout

| Crate | Role | Rule |
|---|---|---|
| `copycopy-core` | model, bounded history, dedup, classification | knows nothing about the OS or the UI |
| `copycopy-platform` | capture, one backend per system | knows nothing about the UI |
| `copycopy` | the binary: iced daemon, window, global shortcut | |

That split was tested for real: when the toolkit changed from egui to iced,
`core` and `platform` did not move a single line. Keep it that way.

## Commands

```bash
cargo check --workspace                    # in a loop while writing
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt
cargo test --workspace                     # the whole suite
cargo build --release -p copycopy          # → target/release/copycopy
```

**Always run in `--release`.** Rust optimises nothing in debug, and a graphics
stack feels it.

```bash
scripts/try.sh                                    # this checkout, beside the installed copy
./target/release/copycopy --demo --open           # window with sample data
./target/release/copycopy --headless --for 20     # console capture, no UI
./target/release/copycopy --screenshot out.png --for 10
```

Full command reference, including every flag: `.claude/cargo.md` — local, not
versioned.

## Conventions

- **English everywhere**: code, comments, logs, commit messages, documentation.
  No French twins of the documents. French lives only in the interface, through
  `l.tr(…)`, and in test data that checks accents on purpose.
- **`README.md` stays short**: what the program is, how to install it, where it
  runs.
- **`docs/notes.md` is for people, and stays short too**: how it works, where it
  runs, the choices worth knowing, the known limits. Keep its tables in step
  with the code — it went stale once already.
- **`.claude/notes.md` is the detailed working log**: measurements, dead ends,
  pitfalls, verification history. Local, not versioned, English only. Read it
  before chasing a bug; add to it when something costs real debugging time.
- **Commit messages are one line.** A Conventional Commits subject and nothing
  else: no body, no trailer. The reasoning goes in the code comments or in
  `.claude/notes.md`, where it can be read later.
- **Conventional Commits**: `feat`, `fix`, `docs`, `refactor`, `perf`, `test`,
  `chore`, with a scope naming the part of the app it touches: `capture`,
  `list`, `preview`, `search`, `lang` (detection and colouring), `theme`,
  `window`, `drag`, `settings`, `i18n`, `ipc`, `install`. A change that only
  matters on one system takes that system instead: `macos`, `windows`, `linux`.
  No scope when nothing fits, and none on `chore: release X.Y.Z`. Lower-case
  imperative subject: `feat(lang): recognise kotlin and swift`.
- Comments explain decisions and traps, not syntax.

## Rules that must not be broken again

Each of these cost real debugging time. Re-introducing them is a regression.

1. **Secret content is never captured.** If the clipboard advertises
   `x-kde-passwordManagerHint`, `org.nspasteboard.ConcealedType`,
   `ExcludeClipboardContentFromMonitorProcessing`, or
   `CanIncludeInClipboardHistory` set to 0, the content is dropped. A clipboard
   manager that remembers passwords is malware by accident.
2. **Row pitch must be exactly `ROW_H`.** The virtualisation computes which
   rows are visible from the scroll offset. Any `spacing` on the list column,
   or vertical margin on a row, makes the spacers drift. Spacing between
   highlights comes from shrinking the *background* inside the row, never the
   row itself.
3. **Never use `stack` as an overlay.** A layer placed over a row stops that
   row from repainting: its text freezes on the first render, then disappears.
   Anything that must sit on top goes through layout. The application has no
   `stack` at all since the Matrix theme and its rain were removed.
4. **Each band centres with `center_y`**, not `row.align_y(Center)`. The latter
   aligns children relative to each other but leaves the band stuck to the top
   of its container.
5. **The filtered list lives in the state**, recomputed only when the query
   changes or a capture arrives — never inside `view()`. That is what holds
   100,000 entries at 59 fps.

## Known defect — gone with the line it was in

The calm redesign removed that second line from the rows, so this can no longer
be seen. Kept for whoever stacks two texts in a row again.

The "source · age" line of a row sometimes fails to draw. It was declared fixed
after six consecutive passes of one scenario; that was premature — the scenario
had simply stopped triggering it. It still occurs, intermittently, on other
paths: freshly captured entries lose the line in some runs and keep it in
others, with no difference in the data.

Ruled out, each by isolating it: `clip`, the resize frame, a `stack` overlay, an
empty source, the payload type, and an image thumbnail in the badge slot.
`view()` always produces the right string — verified by tracing — and the header
(there was a footer then), outside the `scrollable`, always draw.

**Next step is a minimal reproduction**, roughly twenty lines with a scrollable
whose rows hold two stacked texts, to find out whether this is an iced bug worth
reporting upstream or a misuse. Chasing it inside the application has cost
several sessions and produced only eliminations.

Weighed against that: **this has only ever been seen under WSLg, by tooling,
never by someone using the application.** The same workbench has produced four
other phantoms — cursor shapes that never apply, a shortcut invisible to Windows
applications, a Wayland surface XTEST cannot drive, and black window corners
that come out clean on Windows. Treat it as a likely fifth until someone sees it
on a target platform. Do not spend another session on it
without that.

`cargo run --release -p copycopy --example band -- shot.png X0 X1 Y0 Y1` counts
lit pixels in a band, which detects the line without visual inspection.

## Windows traps

Both cost a session, and neither shows up anywhere but on a real Windows run.

- **A taken pipe name is `PermissionDenied`, not `AddrInUse`.** `interprocess`
  creates the named pipe with `FILE_FLAG_FIRST_PIPE_INSTANCE`, and Windows
  refuses with "access denied" when it already exists. Read as a broken IPC,
  every launch started one more resident — five were found running at once,
  none reachable by `--show`, and the window never appeared. `ipc::claim`
  treats both kinds as "name taken".
- **`iced::exit()` does not stop a daemon that never opened a window.** It files
  a request read on the loop's next wake-up, and nothing wakes a windowless
  resident. `--quit` answered "ok" and left the process running. `State::quit`
  therefore ends the process itself if the loop has not let go after
  `QUIT_GRACE`; the log says which of the two happened (`resident stopped` or
  `event loop did not stop`). This matters for autostart, where the resident
  starts without a window.

When something fails on Windows, read `copycopy.log` first, and count the
`copycopy.exe` processes — a duplicate resident explains most "nothing happens".

## What is verified, and what is not

WSL is the development environment, not a target. The program is meant to run
on Windows, native Linux and macOS. Treat WSLg oddities as artefacts of the
workbench, never as product defects — but equally, never take a WSL success as
proof that a target platform works.

- **X11 capture**: run and tested.
- **Windows**: run for real — text and image capture, copying back, the global
  shortcut in daily use, and the rounded corners compositing correctly over the
  desktop (they come out black under WSLg, and only there). Checked on the
  v0.3.0 release binary: the mark in the taskbar, file entries copied back as
  files, and dragging a row out. Built from WSL with
  MinGW
  (`--target x86_64-pc-windows-gnu`); WSL launches the `.exe` directly as a
  native Windows process. The binary is a GUI-subsystem program: no console.
  Output goes to the parent terminal when there is one, otherwise to
  `copycopy.log` beside the database (`console.rs`) — look there first when
  something fails on Windows.
- **macOS**: in daily use on Apple Silicon — text and image capture, Finder file copies,
  the window, the `Cmd+Shift+V` shortcut, copying back, auto-paste. A copy flagged `org.nspasteboard.ConcealedType` is dropped, checked
  against the 0.5.0 resident with an `osascript` probe. Autostart is not checked yet. Finder copies `file:///.file/id=…` reference
  URLs, not paths: they go through `NSURL::filePathURL`. First run found a stale `/tmp/copycopy.sock`
  that left every later launch without IPC; `ipc::claim` now overwrites a
  socket proven dead.
- **Wayland**: written, never executed. Do not describe it as working. The CI
  builds and lints it at every push; that settles "does it compile", and
  nothing else.
- **Global shortcut**: verified on X11, including an actual trigger, and on
  Windows. Under WSL
  it cannot fire from Windows applications — `XGrabKey` only sees keys reaching
  the WSLg X server. That is structural.
- **Pointer behaviour is untestable under WSLg.** The window is a Wayland
  surface, so XTEST reaches the keyboard but not the pointer over it: dragging
  to move or resize cannot be exercised here. WSLg also never applies requested
  cursor shapes, so a cursor that does not change proves nothing about the
  code. Do not chase either of these again.
- **Nor is anything the window's keyboard triggers.** XTEST can fire the global
  shortcut, because `XGrabKey` lives in the X server — but it cannot deliver a
  key *to the window*, which is a Wayland surface. So Enter-to-copy cannot be
  driven from here, and the X11 winit backend is not a way round it: it aborts
  on a missing `libxkbcommon-x11.so`. Test what the window triggers through the
  layer underneath instead — `Setter` and the watcher, as the `echo` example
  does.

Diagnostic tools live as `examples`: `fake_owner`, `press_key`, `echo` and
`targets` (platform), `band`, `edges`, `pixel`, `zoom`, `compare` (app). Prefer
checking a claim with one of them over asserting it.
