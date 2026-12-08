# note-app

A Markdown note-taking desktop app built in Rust with [GPUI Kit](https://gpui-kit.com).
Three-pane layout, plain `.md` files on disk, live preview, and `:emoji` /
slash-command / language-autocomplete suggestions while you type.

> Status: development. Desktop target only for now; the core is UI-agnostic so a
> mobile or web shell can reuse it.

## Features

**Editing**

- Markdown source editor with syntax highlighting (`syntect`, 155 languages)
- Live rendered preview, or side-by-side split view
- Three view modes: Edit, Split, Preview, switched from the header
- Selection toolbar: select text and a formatting bar appears above it
  (bold, italic, strikethrough, code, link, bullet, task, quote)
- Autosave with a 400 ms debounce, flushed again when the window closes

**Suggestions**

- `/` — 11 Markdown commands (`task`, `heading`, `number`, `quote`, `code`,
  `divider`, `bold`, `italic`, `link`, `table`, `bullet`)
- ` ``` ` — language autocomplete for code fences, adds the closing fence for you
- `:xx` — emoji shortcodes from gemoji (`:cactus:` → 🌵), fires after two letters
- Keyboard driven: ↑/↓ to move, Enter to apply, Esc to dismiss

**Organising**

- Sidebar with notebooks, the four note statuses, tags, and trash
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
cargo test --workspace     # 66 tests
cargo clippy --workspace --all-targets
```

## Project layout

```
Cargo.toml              workspace: shared → note-core → desktop
rust-toolchain.toml     pins Rust 1.100.1
crates/shared           paths, errors, timestamps, colour tokens (no UI)
crates/core             domain model, markdown format, storage, search (no UI)
app/desktop             GPUI Kit views and state
```

The dependency direction is one-way: `shared` depends on nothing local,
`note-core` depends on `shared`, and `desktop` depends on both. Nothing in the two
libraries imports GPUI, which keeps them reusable by a future shell.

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
| `seed` | Sample notes on first run only. |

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
| `secondary-f` | Focus the note filter |
| `secondary-e` | Cycle Edit → Split → Preview |
| `secondary-\` | Toggle the sidebar |

While a suggestion popup is open, ↑/↓ move the highlight, Enter applies, Esc
closes. Those keys are captured before the editor sees them, so the caret does not
move.

## Design notes

A few decisions worth knowing before changing things.

**Storage is file-first.** The `.md` file is authoritative; the SQLite index is a
cache. Every launch reconciles the index against the files. If the schema changes,
the index tables are dropped and rebuilt rather than migrated, because there is no
data there to lose.

**Task progress and excerpts are computed, never stored in frontmatter.** Two
sources of truth for the same fact drift apart.

**Checkbox interaction lives in two places on purpose.** Clicking a checkbox in the
preview uses the renderer's `on_task_toggle`; clicking anywhere on a task line in
the editor uses `task_toggle_at_offset`. The preview path additionally needs
`TextSelectionLayer` as a sibling of the text view, or the checkbox click loses to
text selection and never fires.

**The suggestion popup is one widget.** `ActiveMenu::spec()` turns any of the three
menus into a `SuggestionSpec`, and the renderer knows nothing about commands,
languages, or emoji. Adding a fourth trigger means adding a variant and an adapter.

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
