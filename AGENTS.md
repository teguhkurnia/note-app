# Memory

## Project Overview

A Markdown note-taking desktop app in Rust on GPUI Kit. Files on disk (`.md` +
YAML frontmatter) are the source of truth; a SQLite/FTS5 index is derived and
rebuilt from them on launch.

Workspace crate graph is one-way: `shared` → `note-core` → `{desktop, mobile}`.
Nothing in `crates/` imports GPUI, which is what lets both shells share the whole
data layer.

```
crates/shared     paths, errors, timestamps, colour tokens (no UI)
crates/core       model, markdown, storage, index, search (package `note-core`)
app/desktop       GPUI Kit desktop shell
app/mobile        GPUI Kit iOS/Android shell + vendored platform layer
```

See @README.md for the feature list and design rationale.

## Code Style Guidelines

- Descriptive variable names; extract complex conditions into named booleans.
- Follow existing patterns in the file you are editing before introducing a new one.
- No comments unless they explain *why* something is the way it is (a platform
  quirk, a workaround, a non-obvious ordering). The codebase annotates those
  liberally and leaves the obvious alone.
- Structural edits to the editor go through `splice_edit`; a whole-document
  `set_value` resets undo history and scroll.
- Never store what can be computed (task progress, excerpts, list nesting).

## Architecture Notes

### Storage

- `.md` file is authoritative, `index.sqlite` is a cache. Schema changes drop and
  rebuild the index tables rather than migrating.
- Writes are atomic (temp file + rename).
- Images are content-addressed under `<data>/assets/<hash>.<ext>`; notes store the
  relative `assets/…` path.
- `NoteStore` is the single facade the UI talks to.

### Desktop shell

Layered state: `Workspace` owns the root view state, `OpenNote` owns editor +
autosave. Split-view scrolling is proportional and bidirectional, guarded by
`pending_editor_sync` (see README for why the guard must swallow two notifies).

### Mobile shell

- **Same `gpui-kit 0.12` / `gpui-pre 0.3.15` as desktop**, not a downgraded kit.
  The published mobile platform crate pins `gpui-pre 0.3.10`, and Cargo refuses
  two `gpui-pre-macros` versions in one graph, so `app/mobile/vendor/gpui-mobile`
  is a vendored fork patched to 0.3.15 (accesskit 0.9.1, `&WgpuSurfaceConfig` in
  `WgpuContext::new`, no `offscreen` feature, IME/key forwarding, inset ordering).
  Do not "fix" a mobile build error by downgrading gpui-kit.
- One `Workspace` entity, split by responsibility under `src/workspace/`:
  `mod.rs` (state, types, root render), `data` (list queries, counts), `note`
  (open/save/create/trash/back), `selection` (long-press + bulk actions),
  `gestures` (drawer and row swipes), `list`, `note_view`, `drawer`. They are
  all `impl Workspace` blocks with `pub(super)` methods, so state stays shared —
  the split is for navigation, not for ownership.
- Per-frame work is the enemy here: the drawer animates at 60 fps and every
  frame re-renders the shell. `RowData` caches the formatted rows, sidebar tag
  counts are read in `refresh` (not while drawing), and animations are driven by
  `Instant` + `animation_progress` rather than a step count, so a late frame
  skips ahead instead of stretching the motion.
- Note writes are debounced (`SAVE_DEBOUNCE_MS`, 400 ms) and flushed on close,
  on back and before trashing. Saving per keystroke meant a file write, an FTS
  re-index and a list query for every character — the long-note typing lag.
- Assets: `Application::new().with_assets(gpui_kit_assets::Assets::new())`.
  `AllAssets` loads at runtime and fails; icons also fail in **debug** builds
  because cargo-ndk does not embed them. Test with `--release`.

### Mobile layout rules that cost time to rediscover

- **An `absolute` box with no size lays out to zero.** Its children still paint,
  so a button looks right but every press lands on whatever is behind it. Give
  floating controls explicit `.w()/.h()`.
- **`occlude()` only works on a box that has a hitbox of its own.** Pair it with
  `.id(...)` on a wrapper that has a size. `occlude()` blocks what is behind; it
  does not stop the element's own children from receiving taps.
- **Do not leave one screen rendered behind another.** A layer with no hitbox at
  the touch point lets the tap fall through to the layer underneath. Render the
  outgoing screen only while the transition runs (`nav < 0.999`) and put
  `.occlude()` on the incoming one.
- `on_mouse_down` cannot do long-press on touch — GPUI synthesizes mouse-down only
  after the tap ends. Use `LongPressEvent` and map its position to elements
  through per-row bounds recorded by a paint-time canvas (`row_hits`). Anything
  that can be tapped directly (a tag's `×`) should be, rather than hidden behind
  a long press.
- Key events dispatch through **focus**, not window listeners. The root needs a
  `FocusHandle`, `track_focus` and `key_context`, and must take focus on the first
  render. Element-level `on_key_down` works; `window.on_key_event` did not.
- `v_virtual_list` does not respond to touch pan on mobile — use
  `overflow_y_scroll` plus pagination.
- System back does not close the activity: `cx.quit()` leaves it running. The
  vendored layer exposes `move_task_to_back()`.
- `gpui_mobile::safe_area_insets()` is iOS-only (always 0 on Android). Android
  needs the platform inset read and divided by the scale factor.
- Insets must be updated **before** `handle_resize()` and followed by
  `request_frame()`, otherwise relayout uses the stale inset.
- The IME inset must not be applied twice — Android already does `adjustResize`.
- Drawer animation: ease-out (`1 - (1-t)^3`), ~240 ms. Smoothstep starts at zero
  velocity and reads as lag after the finger is released. A pan release must be
  handled before the horizontal-direction check, since `Ended` carries no delta.
- Horizontal pans need `window.prevent_default()` to claim the gesture; Android's
  back gesture owns the left edge, so do not start from edge drags.

## Common Workflows

```bash
cargo run -p desktop                 # desktop
cargo test --workspace               # 165 tests
cargo clippy --workspace --all-targets
```

Mobile (Linux host, real device):

```bash
export ANDROID_HOME=/opt/android-sdk
export ANDROID_NDK_HOME=$ANDROID_HOME/ndk/27.2.12479018
export PATH="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin:$PATH"
export CARGO_TARGET_DIR=~/.cache/note-mobile-target

./app/mobile/build-android.sh --release              # APK
adb install -r app/mobile/android/gradle/app/build/outputs/apk/release/app-release.apk
adb shell am start -n io.noteapp.mobile/dev.gpui.mobile.GpuiActivity
```

- Always build `--release` for device testing: debug APKs are hundreds of MB and
  take minutes to install; release is ~22 MB.
- `INSTALL_FAILED_USER_RESTRICTED` on HyperOS:
  `adb shell settings put secure adb_install_need_confirm 0`.
- `adb input tap` takes **physical** pixels. Screenshots are also physical, so do
  not mix in logical coordinates (density is ~1.36× away from a 944-wide view).
- iOS type-checks for `aarch64-apple-ios` but cannot link here: bundled SQLite
  needs `xcrun`, i.e. macOS with Xcode.

## Data hygiene

Samples are seeded once (`samples-seeded` marker). When testing against a device,
create throwaway notes rather than editing the seeded ones, and purge them
(both All Notes and Trash) before finishing.
