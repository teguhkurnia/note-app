# Product Requirements Document — note-app

| | |
| --- | --- |
| **Product** | note-app — a local-first Markdown note app |
| **Status** | MVP delivered; post-MVP scoped below |
| **Version** | 0.1.0 |
| **Last updated** | 2026-12-07 |

---

## 1. Problem

Developers and technical writers keep notes next to their work, but most note apps
fail them in one of two ways:

- **Cloud-first tools** own the storage. Notes are trapped behind an account, a
  proprietary format, and a network connection. Searching them offline is slow or
  impossible.
- **Plain Markdown editors** get storage right but stay visually flat: no status,
  no notebooks, no tags, no way to see progress across a project.

The result is notes scattered across `.md` files, sticky apps, and ticket comments,
with no single place that both respects the file format and gives structure.

## 2. Goals

1. **The file is the product.** Notes stay readable `.md` files with plain
   frontmatter, editable by any tool, readable in any viewer.
2. **Structure without a database lock-in.** Notebooks, statuses, and tags are
   metadata on the file, not rows in a system the user cannot inspect.
3. **Fast enough to feel instant.** Opening, filtering, and searching thousands of
   notes should not have a perceptible delay.
4. **Keyboard-first.** Writing and organising should not require the mouse.
5. **One codebase, more than one platform later.** The domain and storage layer
   must not depend on the desktop UI.

## 3. Non-goals

Explicitly out of scope, so the product does not drift:

- Real-time collaboration and multi-user sync
- Cloud accounts, hosted storage, or a server component
- Rich-text/Notion-style block editing (the editor is Markdown source, not WYSIWYG)
- Mobile app in this milestone (the *architecture* allows it; the deliverable does not)
- Encryption at rest
- Plugin marketplace

## 4. Target users

**Primary — the developer who keeps a work journal.** Writes daily notes, tracks
tasks inside them, wants to find "that thing I wrote about the migration" three
months later. Lives in a terminal and an editor; resents tools that fight them.

**Secondary — the writer organising research.** Many short notes per topic, tagged
and grouped, needing a fast filter more than a full-text search.

## 5. User stories

| # | As a… | I want to… | So that… |
| --- | --- | --- | --- |
| 1 | developer | open the app and immediately see my most recent note | I resume work without clicking around |
| 2 | developer | create a note and start typing without reaching for the mouse | capture a thought before it escapes |
| 3 | developer | see every note for a notebook, status, or tag | I know what is in flight versus done |
| 4 | developer | click a checkbox in the note and have it persist | task tracking lives in the text, not beside it |
| 5 | developer | type `:cactus` and get 🌵 | I can add a visual marker without leaving the keyboard |
| 6 | developer | start a code fence and pick a language | the code block is highlighted without remembering the token |
| 7 | developer | delete a note and get it back | a misclick does not destroy work |
| 8 | developer | edit a `.md` file in vim and have the app pick it up | the app never becomes the only way in |
| 9 | writer | filter a long list as I type | narrowing to one note takes seconds |

## 6. Functional requirements

### 6.1 Notes

| ID | Requirement | Status |
| --- | --- | --- |
| N1 | Create, read, update, delete notes | Done |
| N2 | Title, body, status, notebook, tags per note | Done |
| N3 | Four statuses: Active, On Hold, Completed, Dropped | Done |
| N4 | Delete moves to trash; restore and permanent delete available | Done |
| N5 | Renaming retitles the file without losing identity | Done |
| N6 | Autosave within ~0.5 s of the last keystroke | Done |
| N7 | Unflushed edits are written before the window closes | Done |
| N8 | Note Templates: reuse a tagged note as a starting point | Partial — filters by tag, no picker |

### 6.2 Organisation

| ID | Requirement | Status |
| --- | --- | --- |
| O1 | Sidebar with All Notes, notebooks, statuses, tags, trash | Done |
| O2 | Live counts per notebook, status, and tag | Done |
| O3 | Filter by notebook, status, tag, and free text, combined | Done |
| O4 | Move a note between notebooks | Done |
| O5 | Add and remove tags inline | Done |
| O6 | Create a notebook from the sidebar | Done |
| O7 | Rename or delete a notebook | Not started |

### 6.3 Editing

| ID | Requirement | Status |
| --- | --- | --- |
| E1 | Markdown source editor with line numbers | Done |
| E2 | Syntax highlighting in the editor | Done |
| E3 | Rendered preview with code highlighting | Done |
| E4 | Edit / Split / Preview modes | Done |
| E5 | Task checkboxes toggle from the editor | Done |
| E6 | Task checkboxes toggle from the preview | Done |
| E7 | Selection toolbar above selected text | Done |
| E8 | Toolbar: bold, italic, strikethrough, code, link, bullet, task, quote | Done |
| E9 | Numbered list via `/number` | Done |
| E10 | Table insertion via `/table` | Done |

### 6.4 Suggestions

| ID | Requirement | Status |
| --- | --- | --- |
| S1 | `/` opens a command menu filtered by typing | Done |
| S2 | Code-fence language autocomplete, with closing fence | Done |
| S3 | `:xx` emoji shortcodes, triggering at two letters | Done |
| S4 | Keyboard navigation: arrows, Enter, Esc | Done |
| S5 | Popup opens below the caret, flips above near the bottom | Done |
| S6 | Highlight stays visible while navigating a long list | Done |
| S7 | Popup opens within one frame of the keystroke | Done |

### 6.5 Storage and data integrity

| ID | Requirement | Status |
| --- | --- | --- |
| D1 | `.md` + YAML frontmatter is the source of truth | Done |
| D2 | Writes are atomic; no partial file after a crash | Done |
| D3 | Index rebuilds from files when deleted or outdated | Done |
| D4 | External file edits are picked up on next launch | Done |
| D5 | Full-text search across body, not only title | Done |
| D6 | Notes without frontmatter still load | Done |
| D7 | Sample notes are seeded once, never over an existing library | Done |

### 6.6 Platform

| ID | Requirement | Status |
| --- | --- | --- |
| P1 | Custom title bar with native window controls | Done |
| P2 | Resizable panels, widths persisted | Done |
| P3 | Single repository, one workspace | Done |
| P4 | macOS and Windows builds verified | Not started |
| P5 | Dark mode toggle | Not started |

## 7. Non-functional requirements

| Area | Requirement |
| --- | --- |
| **Startup** | Cold start under 2 s with 1,000 notes; index reconciliation on the launch path must stay under a frame budget at that size |
| **Interaction** | A keystroke that opens or updates a suggestion popup must not exceed one frame (>16 ms) of work |
| **Scale** | 5,000 notes without the list or filter degrading; virtualised rendering, not a full rebuild |
| **Durability** | No data loss on crash or forced close; atomic writes and a flush on window close |
| **Portability** | `crates/shared` and `crates/core` must not depend on GPUI |
| **Recoverability** | Deleting the index must be a non-event |

## 8. Constraints and technical decisions

| Decision | Rationale |
| --- | --- |
| GPUI Kit 0.12 for the UI | GPU-accelerated Rust UI with a component set; keeps the whole app in one language |
| `syntect` over `tree-sitter` | 155 languages for a few MB, versus tens of MB per grammar set. Highlighting, not structural editing |
| `tree-sitter` over `syntect` for source highlighting | Incremental re-parse keeps a keystroke cheap; syntect re-highlighted the whole document (~150ms on 30 KB). The broad `two_face` grammar list is kept only for the fence-language *picker*, which needs names, not parsers |
| SQLite FTS5 as a derived index | Full-text search and counts need a query engine; keeping it derived means it can always be thrown away |
| Rust pinned to 1.100.1 | `gpui-pre-macros` uses `str::trim_prefix`, unstable earlier |
| Second-precision timestamps | Readable frontmatter, stable file diffs |
| YAML frontmatter over TOML/JSON | Readable in the file, familiar to Markdown users |

## 9. Risks

| Risk | Impact | Mitigation |
| --- | --- | --- |
| GPUI is pre-1.0; APIs break between releases | Rework on upgrade | Pin the version; keep GPUI confined to the shells (`app/desktop`, `app/mobile`), never the libraries |
| Mobile platform layer lags the GPUI version Kit pins | Mobile build breaks on a Kit upgrade | The layer is vendored in `app/mobile/vendor`, so the fix is a local patch rather than waiting on upstream |
| Editor internals are private, limiting what can be customised | Some interactions need workarounds | Document each workaround where it lives (see README design notes) |
| Index reconciliation is O(notes) at launch | Slow cold start at large libraries | Measured acceptable at current scale; move to mtime-diffing if it regresses |
| No sync | Users with several machines must manage files themselves | Out of scope; the folder is portable, so an external tool can sync it |
| Platform coverage unverified | Surprises on macOS/Windows | Treat as untested rather than supported |

## 10. Success metrics

For a local app with no telemetry, these are observed by hand:

- Typing in a 1,000-note library never produces a visible stutter
- A filter keystroke updates the list within one frame
- Deleting `index.sqlite` and relaunching restores every note, count, and search
  result
- Editing a file in another editor and relaunching shows the change
- Killing the app mid-edit loses at most the last few hundred milliseconds

## 11. Post-MVP scope

Ordered by expected value, not effort.

**Next**

1. Notebook rename and delete
2. Template picker: create a note from a template
3. Dark mode toggle in the header
4. Note-level search that spans notebooks, not just the current filter

**Later**

5. Attachment and image paste (`ClipboardEntry::Image` is already reachable)
6. Backlinks between notes by title or id
7. Export: single note or notebook to HTML/PDF
8. Optional sync through an external folder service

**Explicitly deferred**

- WYSIWYG editing
- Multi-user collaboration
- Mobile and web shells (blocked on a reusable core, which already exists)

## 12. Open questions

- Should status live in frontmatter, or be derived from task completion? *Current: explicit frontmatter, because a note can be done with open tasks.*
- Should notebooks be a single level or allow nesting? *Current: flat; nesting changes the file format.*
- Is the `template` tag the right mechanism, or should templates be a separate folder? *Current: a tag, so it needs no new storage.*
