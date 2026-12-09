# note-app

A Markdown note-taking desktop app built in Rust with [GPUI Kit](https://gpui-kit.com).
Three-pane layout, plain `.md` files on disk, live preview, and `:emoji` /
slash-command / language-autocomplete suggestions while you type.

> Status: development. Desktop target only for now; the core is UI-agnostic so a
> mobile or web shell can reuse it.

## Features

**Editing**

- Markdown source editor with incremental syntax highlighting (`tree-sitter`),
  so typing only re-parses the changed region instead of the whole document
- Fenced code blocks in the preview are highlighted for the tree-sitter grammar
  set (Rust, Python, JS/TS, Go, C/C++, and more)
- Live rendered preview, or side-by-side split view whose scroll position follows
  the source editor proportionally
- Three view modes: Edit, Split, Preview, switched from the header
- Selection toolbar: select text and a formatting bar appears above it
  (bold, italic, strikethrough, code, link, bullet, task, quote). The inline
  markers are a *toggle*: click once to wrap, again to unwrap, so repeated clicks
  never stack `****text****`
- Autosave with a 400 ms debounce, flushed again when the window closes

**Suggestions**

- `/` — 11 Markdown commands (`task`, `heading`, `number`, `quote`, `code`,
  `divider`, `bold`, `italic`, `link`, `table`, `bullet`)
- ` ``` ` — language autocomplete for code fences, adds the closing fence for you
- `:xx` — emoji shortcodes from gemoji (`:cactus:` → 🌵), fires after two letters
- Keyboard driven: ↑/↓ to move, Enter to apply, Esc to dismiss

**Organising**

- Sidebar with notebooks, the four note statuses, tags, and trash
- Rename or delete notebooks from the sidebar's right-click menu; a delete moves
  its notes into Inbox first, and Inbox itself cannot be deleted
- Filterable virtualised note list with excerpt, relative time, and task progress
- Status dropdown, notebook dropdown, tag chips with removal
- Soft delete to trash, restore, or delete permanently

**Storage**

- Plain `.md` files with YAML frontmatter are the source of truth
- SQLite (FTS5) index is derived: delete it and it rebuilds from the files
- Atomic writes (temp file + rename), so a crash never truncates a note

## Requirements

- **Rust 1.100.1** — pinned in `rust-toolchain.toml`. `gpui-pre-macros` uses
  `str::trim_prefix`, which is unstable on earlier toolchains.
- Linux: X11 or Wayland session **with a working Vulkan driver**. Without one the
  process starts but no window appears.

Ubuntu 24.04 system packages:

```bash
sudo apt install -y gcc g++ clang libfontconfig-dev libwayland-dev \
  libwebkit2gtk-4.1-dev libxkbcommon-x11-dev libx11-xcb-dev \
  libssl-dev libzstd-dev libvulkan1 vulkan-validationlayers
```

macOS needs Xcode Command Line Tools; Windows needs the MSVC toolchain with the
Visual Studio C++ workload.

## Build and run

```bash
cargo run -p desktop
```

First build compiles the GPUI stack and takes a while. Later builds are fast.

```bash
cargo test --workspace
cargo clippy --workspace --all-targets
```

### Mobile

Android and iOS each need their platform toolchain; neither builds from the
plain desktop prerequisites.

```bash
# Android — needs the NDK and cargo-ndk
rustup target add aarch64-linux-android
cargo install cargo-ndk
./app/mobile/build-android.sh --release        # add --emulator to launch one

# iOS — needs macOS, Xcode 15+, and XcodeGen
brew install xcodegen
./app/mobile/build-ios.sh --simulator
```

`ANDROID_NDK_HOME` (or a standard SDK install under `~/Android/Sdk`,
`/opt/android-sdk`) must point at an NDK. The APK lands in
`app/mobile/android/gradle/app/build/outputs/apk/`.

## Project layout

```
Cargo.toml              workspace: shared → note-core → {desktop, mobile}
rust-toolchain.toml     pins Rust 1.100.1
crates/shared           paths, errors, timestamps, colour tokens (no UI)
crates/core             domain model, markdown format, storage, search (no UI)
app/desktop             GPUI Kit desktop shell
app/mobile              GPUI Kit iOS/Android shell
```

The dependency direction is one-way: `shared` depends on nothing local,
`note-core` depends on `shared`, and the two shells depend on both. Nothing in
the libraries imports GPUI, which is what lets the desktop and mobile shells
share the whole data layer.

### `crates/shared`

| Module | Contents |
| --- | --- |
| `paths` | `AppPaths` — data dir, `notes/`, `trash/`, `index.sqlite`, `config.json`. Honour `NOTE_APP_DATA_DIR`. |
| `error` | `Error` / `Result` plus an `IoContext` helper that adds the failing path. |
| `time` | `Timestamp` (UTC, second precision) with `humanize()` → `"2 hours ago"`. |
| `theme` | Status and tag colours as raw RGB, so this crate stays UI-agnostic. |
| `constants` | Panel widths, debounce timings, toast duration. |

### `crates/core` (package `note-core`)

| Module | Contents |
| --- | --- |
| `model` | `Note`, `NoteSummary`, `NoteStatus`, `NoteFilter`, `Notebook`, `Tag`, ids. |
| `markdown` | Frontmatter split/parse/render, fence-aware task counting, excerpt, slugify. |
| `repo::fs` | Atomic writes, trash and restore, readable file names. |
| `repo::index` | SQLite schema, FTS5 search, counts, tag aggregation. |
| `store` | `NoteStore` — the single facade the UI talks to. |
| `slash` | Slash-command table and trigger parser. |
| `language` | Code-fence language list, match ranking, fence completion. |
| `emoji` | Gemoji shortcodes, trigger parser, capped matching. |

### `app/desktop`

| Module | Contents |
| --- | --- |
| `state` | `Workspace` (root view state), `OpenNote` (editor + autosave), menus. |
| `views/editor_pane` | Header, source editor, preview, floating toolbar, suggestion popup. |
| `views/note_list` | Virtualised, filterable list of note rows. |
| `views/sidebar` | Notebooks, statuses, tags, trash. |
| `views/titlebar` | Custom window chrome. |
| `suggestion` | `SuggestionSpec` — the one display model all three popups render. |
| `prefs` | Key bindings and persisted UI preferences. |
| `theme` | Applies the light theme, maps RGB tokens to GPUI colours. |

`seed` moved to `note_core::sample` once the mobile shell needed the same
first-run samples.

### `app/mobile`

| Module | Contents |
| --- | --- |
| `lib` | Platform entry points: `android_main` (Android) and `gpui_ios_register_app` (iOS). |
| `workspace` | The mobile shell, split by job: `mod` (state, root render), `data` (list queries, counts), `note` (open/save/create/trash/back), `selection`, `gestures`, `list`, `note_view`, `drawer`. All are `impl Workspace` blocks over one entity. |
| `theme` | Applies the light theme, maps RGB tokens to GPUI colours. |
| `vendor/gpui-mobile` | Pinned mobile platform layer (see below). |

A phone has room for one column, not three, so the shell swaps between a list
and an open note instead of laying them side by side. The note screen keeps the
desktop header's vocabulary — notebook picker, wrapping title, status menu, tag
chips (added from the `+` chip, removed with the `×` inside each chip), an
Edit/Preview switch — and drops split view, which needs the second column a
phone does not have. Storage, filters and markdown rendering are `note_core`, unchanged.

**Why the platform layer is vendored.** `gpui-pre-mobile` pins `gpui-pre
=0.3.10`, while GPUI Kit 0.12 pins `=0.3.15`; Cargo refuses to resolve two
versions of `gpui-pre-macros`, so the published crate cannot be combined with
our Kit. The vendored copy is the upstream `main` branch with two adaptations
to 0.3.15: `accesskit_android` bumped to 0.9.1 (accesskit 0.25 returns
`TreeUpdate` by value), and `WgpuContext::new` teaches the Android and iOS call
sites the extra `&WgpuSurfaceConfig` argument. The unused `offscreen`
(render-to-image) feature is removed.

**What is verified.** Android is proven end to end on Linux: `cargo check
--target aarch64-linux-android` clean, and `build-android.sh --release`
produces a 21 MB APK containing the stripped `libnote_mobile.so`. iOS has not
been compiled here — `libsqlite3-sys` (bundled SQLite) needs `xcrun`, so the
iOS build requires macOS with Xcode. The vendored layer itself does type-check
for `aarch64-apple-ios`; only the SQLite dependency blocks the full crate.

## Data on disk

```
~/.local/share/note-app/        # XDG on Linux; NOTE_APP_DATA_DIR overrides
├── notes/                      # one file per note
│   └── create-a-habit-tracker-8f3a1c2d.md
├── trash/                      # soft-deleted notes
├── index.sqlite                # derived; safe to delete
├── config.json                 # panel widths and editor mode
└── samples-seeded              # marker: samples were already written once
```

A note file:

```markdown
---
id: 8f3a1c2d-...
title: Create a habit tracker
status: active
notebook: work
tags:
- work
- bug
created: 2026-12-07T04:50:22Z
updated: 2026-12-07T05:12:09Z
---

## Concept

A tiny web app for tracking daily habits.

## Tasks

- [ ] Scaffold the project
- [x] Set up routing
```

Files are safe to edit outside the app: the index reconciles from disk on every
launch, and a note without frontmatter still loads (its title comes from the first
heading, its id is derived from the file name).

## Keyboard shortcuts

`secondary` is Cmd on macOS and Ctrl elsewhere.

| Shortcut | Action |
| --- | --- |
| `secondary-n` | New note, title selected |
| `secondary-s` | Save now |
| `secondary-q` | Save and quit |
| `secondary-f` | Focus the note filter |
| `secondary-e` | Cycle Edit → Split → Preview |
| `secondary-\` | Toggle the sidebar |
| `secondary-shift-f` | Toggle focus mode (hide sidebar and note list) |

While a suggestion popup is open, ↑/↓ move the highlight, Enter applies, Esc
closes. Those keys are captured before the editor sees them, so the caret does not
move.

### List continuation

Pressing Enter on a list or quote line starts the next item automatically:
`- [ ] ` and `- ` repeat their marker, `1. ` increments to `2. `, and `> `
continues the quote (nesting depth is preserved). Indentation carries over. On an
empty item, Enter removes the marker and ends the list instead. Shift+Enter always
inserts a plain newline.

### Smart indent

Tab and Shift+Tab move the caret's list item one nesting level deeper or
shallower, snapped to the canonical two-space level, and the surrounding ordered
list renumbers itself. On a non-list line Tab falls through to the editor, so it
still inserts an indent. List markers are tinted by nesting depth (blue, amber,
green, purple) so structure reads at a glance; the colours are decorations, not
text, so they never affect the saved Markdown.

### Tables

`/table` inserts a two-column pipe table, and writing one by hand is just as
quick — Enter does the structural work:

- Type a header row, e.g. `| Name | Age`, then Enter. The row's missing trailing
  pipe is sealed and a `| --- |` delimiter sized to the header's column count is
  inserted, followed by a blank body row with the caret in its first cell. So a
  lone `| Name | Age` + Enter becomes a valid three-line table.
- Enter anywhere in a formed table appends a new row (matching the current column
  count); if the caret's row is still open, it is sealed first.
- Tab and Shift+Tab walk the caret between cells; Tab past the last cell adds a
  row.

Fenced code blocks are left alone, so a code sample that happens to contain pipes
is not mistaken for a table.

### Smart link pasting

Paste a bare http(s) URL and the editor inserts it, then opens a menu of link
formats: plain URL, `[Title](url)`, `[](url)` with the caret placed inside the
label, and `<url>`. The page `<title>` is fetched in the background over a real
HTTP client and fills in the "With page title" row when it arrives — focus never
leaves the editor. Esc leaves the URL as plain text; anything that is not a single
URL pastes normally.

### Images

Paste an image from the clipboard or drop an image file onto the editor and it is
stored under the data directory's `assets/` folder, named by a hash of its bytes,
then inserted as `![](assets/<hash>.<ext>)`. Identical images are stored once.
Notes reference assets by that relative path, which the preview resolves back to
the file; remote and data URLs still render through the normal loader.

Images resize from Markdown using Marp's alt-text syntax — `![w:200px](…)`,
`![h:120](…)`, `![Diagram w:50%](…)` — and the caption is preserved. With the
caret inside an image, a small **Size** toolbar floats above it offering Auto,
Small (30%), Half (50%), and Full (100%); choosing one rewrites only the alt text.
Bare numbers are pixels; percentages are relative to the available width.

## Design notes

A few decisions worth knowing before changing things.

**Storage is file-first.** The `.md` file is authoritative; the SQLite index is a
cache. Every launch reconciles the index against the files. If the schema changes,
the index tables are dropped and rebuilt rather than migrated, because there is no
data there to lose.

**Task progress and excerpts are computed, never stored in frontmatter.** Two
sources of truth for the same fact drift apart.

**Images are content-addressed assets, not note-relative files.** Paste and drop
write to `<data>/assets/<hash>.<ext>` (`note_core::assets`) and the note stores the
relative `assets/…` path, so notes stay portable and identical images dedupe. The
preview maps that path back to disk through a `MarkdownPlugin` (`ImageSizePlugin`)
that also renders Marp `w:`/`h:` sizing the built-in renderer ignores. That plugin
is *block-level*: it claims a paragraph only when it holds a single sized image
and renders it in a `w_full` block, because the inline path measures images at
max-content and a `50%` width would not resolve there. Unsized images and images
sharing a line with text fall through to the built-in renderer. The resize toolbar
only rewrites alt text, so it never changes the saved URL.

**List structure is derived from the text, never stored.** `note_core::markdown`
parses markers for continuation, smart indent, renumbering, and marker colouring
from the body itself. Marker colour is a `TextDecoration` collection on the editor,
rebuilt after each change; it never touches the saved Markdown. Structural edits
(indent/outdent) are applied as a minimal splice (`splice_edit`) so undo history
and scroll position survive — a whole-document `set_value` would reset both.

**Checkbox interaction lives in two places on purpose.** Clicking a checkbox in the
preview uses the renderer's `on_task_toggle`; clicking the `[ ]`/`[x]` marker in the
editor uses `task_toggle_at_offset`. Only the marker toggles — a click on the task
text falls through so the caret lands there. The preview path additionally needs
`TextSelectionLayer` as a sibling of the text view, or the checkbox click loses to
text selection and never fires.

**The suggestion popup is one widget.** `ActiveMenu::spec()` turns any of the three
menus into a `SuggestionSpec`, and the renderer knows nothing about commands,
languages, or emoji. Adding a fourth trigger means adding a variant and an adapter.

**Split view scroll is proportional and bidirectional.** The source editor owns a
scroll position the app can read (`scroll_y_f64`), and the preview's scroll area
tracks a `ScrollHandle` the workspace holds (`preview_scroll`), so no built-in
scrollbar wrapper is used.

- Editor → preview: the editor's notify (which already fires on scroll) runs
  `sync_preview_scroll`, mapping the editor's offset to a 0–1 fraction of its
  scrollable range (`note_core::markdown::scroll_fraction`) and setting the
  preview to the same fraction of its range.
- Preview → editor: the preview's `on_scroll` runs `sync_editor_scroll` (deferred
  one frame, so the event's delta has settled), mapping the preview's fraction
  back onto the editor via `offset_for_fraction`.

Proportional, not line-locked, because the two sides wrap and lay out at
different heights; mapping by fraction keeps top aligned to top and bottom to
bottom.

The two directions cannot fight, which is what keeps preview scrolling smooth:
programmatically setting the preview handle does not emit a scroll event, and
`sync_preview_scroll` ignores the editor notify its own push caused. That guard
has to account for a GPUI detail — `set_scroll_y_f64` is *deferred*, so the
editor notifies twice: once before layout still reporting the old offset, then
again with the requested one. `pending_editor_sync` stores `(old, requested)` and
swallows both; treating the stale first notify as a real scroll is what made the
preview jitter (it got pushed back a frame, then forward). Any offset matching
neither is a genuine user scroll and clears the guard, so it never locks out.

**Theme fonts must be installed families.** A `font_family` the platform does not
have is used as-is with no fallback, so every weight/style lookup (bold 700,
italic) fails and that text draws in the regular face — which is why pinned-but-
uninstalled fonts made preview bold/italic look unrendered. `theme::init` only
names a family it finds in `text_system().all_font_names()`, preferring the
design's fonts and falling back to an installed one; when none match it leaves the
component's own default, which it resolves to an installed family.

**Source highlighting is tree-sitter, not syntect.** syntect has no incremental
mode, so gpui-component re-parsed the entire document on every keystroke. Its
Markdown grammar under the `fancy-regex` backend measured ~48 ms per keystroke on
a 2 KB note and ~150 ms on 30 KB — the typing lag. tree-sitter parses
incrementally (0.3–7 ms on the same sizes) and, once it is enabled,
gpui-component disables syntect entirely. The `tree-sitter-languages` feature is
on so preview code fences keep their colours. The fence *language picker*
(`note_core::language`) is independent: it still lists the broad syntect grammar
set, because every one of those names is a valid fence token even where no
tree-sitter grammar colourises it.

**Popups are positioned from window coordinates, so they render at the root.**
Any deeper, `left`/`top` become relative to an ancestor and the popup drifts away
from the caret. Inside the popup, only the row list scrolls, so the border stays
put.

**Scroll offsets are computed from the row index, not accumulated.** GPUI's
`child_bounds` only refresh on the next paint, so chaining corrections off them
overshoots.

## Known limitations

- Toolbar formatting applies to the open note only; there is no multi-note or
  bulk edit.
- Note Templates filters by a `template` tag, but there is no template picker UI.
- No note search across notebooks from the command palette; filtering is per view.
- Dark mode is not exposed in the UI, though the theme layer supports it.
- Windows and macOS builds are untested on real hardware.
