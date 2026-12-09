//! The mobile shell: one column, list → note.
//!
//! The desktop puts the notebook/status/tag sidebar, the note list, and the
//! editor side by side. A phone has room for one of them, so the same data is
//! presented as two screens that swap: the list, and the open note. Everything
//! below the views — storage, filters, markdown — is `note_core`, unchanged.
//!
//! The shell is split by responsibility, all as `impl Workspace` blocks:
//!
//! - `data` — loading the list, the scope filter, sidebar counts
//! - `note` — opening, saving, creating, trashing, back navigation
//! - `selection` — long-press selection and the bulk actions
//! - `gestures` — drawer and row swipes, their settle animations
//! - `list` — the header, rows, and their paging
//! - `note_view` — the editor/preview screen
//! - `drawer` — the sidebar panel
//!
//! This file keeps the state, the types, and the root render.

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _,
    button::{Button, ButtonVariants as _},
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    menu::{DropdownMenu as _, PopupMenuItem},
    text::markdown,
    v_flex,
};
use gpui_kit::prelude::{FluentBuilder as _, InteractiveElement as _};
use gpui_kit::*;
use std::cell::RefCell;
use std::rc::Rc;

use note_core::{Note, NoteFilter, NoteId, NoteStatus, NoteStore, NoteSummary, Notebook};

use crate::theme;

mod data;
mod drawer;
mod gestures;
mod list;
mod note;
mod note_view;
mod selection;

/// Header slot heights, shared by the normal header and the selection bar so
/// swapping one for the other never moves the list.
const HEADER_ROW: f32 = 40.0;
const HEADER_COUNT: f32 = 20.0;
const HEADER_SEARCH: f32 = 58.0;
const HEADER_HEIGHT: f32 = HEADER_ROW + HEADER_COUNT + HEADER_SEARCH;

/// Notes fetched per page. A phone shows a handful of rows at a time, so the
/// library is paged instead of materialised: `NoteStore::query` has no limit of
/// its own, and loading every note blocked the UI thread on large libraries.
const PAGE_SIZE: usize = 60;

/// Width of the slide-in sidebar, in logical pixels.
const DRAWER_WIDTH: f32 = 300.0;

/// How far the drawer must be dragged before releasing opens it.
///
/// A fraction rather than a distance: the drawer tracks the finger, so the
/// question at release is "did the user pull it most of the way".
const DRAWER_OPEN_THRESHOLD: f32 = 0.5;

/// How far a row slides left to reveal its delete action, in logical pixels.
const ROW_SWIPE_WIDTH: f32 = 104.0;

/// How far a swiped row must travel before releasing keeps it open.
///
/// A fraction of the reveal width, so a short flick short of the button snaps
/// back instead of leaving a sliver of red showing.
const ROW_SWIPE_THRESHOLD: f32 = 0.4;

/// How long typing settles before the note is written.
///
/// Writing on every keystroke meant a file write, a full-text re-index and a
/// list query per character, which is what made long notes feel laggy.
const SAVE_DEBOUNCE_MS: u64 = 400;

/// Animation lengths, in milliseconds.
const DRAWER_MS: u64 = 240;
const NAV_MS: u64 = 240;
const SWIPE_MS: u64 = 176;

/// Which of the two screens is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    /// The filtered list of notes.
    List,
    /// One note, open for editing.
    Note,
}

/// How the open note is displayed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Preview,
    Edit,
}

/// The open note, kept in memory while it is edited.
struct OpenNote {
    note: Note,
    editor: Entity<TextareaState>,
    /// Multi-line on purpose: a title that wraps keeps the whole title readable
    /// on a phone, where a single-line field hid everything past the first
    /// screen-width. Newlines are collapsed on save.
    title: Entity<TextareaState>,
    /// Inline field for adding a tag, shown in the meta row on demand.
    tag_input: Entity<InputState>,
}

/// Which dimension the list is narrowed by, shown as filter chips.
///
/// The desktop puts these in a sidebar; a phone has no room for one, so they
/// are a chip row above the list instead.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Scope {
    /// Everything that is not trashed.
    All,
    /// Notes built from a template, recognised by their `template` tag.
    Templates,
    /// One notebook.
    Notebook(usize),
    /// One status.
    Status(NoteStatus),
    /// One tag.
    Tag(String),
    /// Deleted notes, restorable from this view.
    Trash,
}

/// Row index and the bounds it was painted at, shared with the paint callbacks.
type RowHits = Rc<RefCell<Vec<(usize, Bounds<Pixels>)>>>;

/// One list row, formatted once per data change.
///
/// The row renderer runs on every frame of the drawer animation; doing the
/// string work (relative time, excerpt, tag list, task label) there meant it
/// was redone 60 times a second for every visible row.
struct RowData {
    id: NoteId,
    status: NoteStatus,
    // `SharedString` is refcounted, so drawing a row is a pointer copy rather
    // than a fresh allocation for every string on screen.
    title: SharedString,
    excerpt: SharedString,
    updated: shared::Timestamp,
    updated_label: SharedString,
    tags: Vec<SharedString>,
    /// `None` when the note has no tasks; otherwise "2 of 4".
    progress: Option<SharedString>,
}

impl From<&NoteSummary> for RowData {
    fn from(summary: &NoteSummary) -> Self {
        Self {
            id: summary.id,
            status: summary.status,
            title: summary.title.clone().into(),
            excerpt: summary.excerpt.clone().into(),
            updated: summary.updated,
            updated_label: summary.updated.humanize().into(),
            tags: summary.tags.iter().map(Into::into).collect(),
            progress: (!summary.progress.is_empty())
                .then(|| SharedString::from(summary.progress.label())),
        }
    }
}

/// Everything one sidebar row needs to draw itself.
struct SidebarRow {
    id: (&'static str, usize),
    label: SharedString,
    count: Option<usize>,
    active: bool,
    icon: Option<IconName>,
    dot: Option<Hsla>,
}

impl SidebarRow {
    fn new(id: (&'static str, usize), label: impl Into<SharedString>, active: bool) -> Self {
        Self {
            id,
            label: label.into(),
            count: None,
            active,
            icon: None,
            dot: None,
        }
    }

    fn count(mut self, count: impl Into<Option<usize>>) -> Self {
        self.count = count.into();
        self
    }

    fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    fn dot(mut self, color: Hsla) -> Self {
        self.dot = Some(color);
        self
    }
}

pub struct Workspace {
    store: NoteStore,
    notebooks: Vec<Notebook>,
    screen: Screen,
    mode: Mode,
    filter: NoteFilter,
    /// Chooses the dimension `filter` is narrowed by.
    scope: Scope,
    /// Notes matching the filter, at most `PAGE_SIZE` of them.
    summaries: Vec<NoteSummary>,
    /// `summaries` pre-formatted for drawing.
    ///
    /// Rebuilt when the data changes, not on every frame: the drawer animates
    /// at 60 fps and formatting titles, excerpts and relative times per frame
    /// was what made opening the sidebar feel heavy.
    rows: Vec<RowData>,
    /// Whether `summaries` is only the first page.
    has_more: bool,
    /// Live note count per notebook, for the sidebar rows.
    notebook_counts: Vec<(note_core::NotebookId, usize)>,
    /// Tag counts for the sidebar.
    ///
    /// Read from the index in `refresh`, not while drawing: the drawer
    /// re-renders every frame of its animation, and a SQLite query per frame
    /// is what made the sidebar button feel slow to respond.
    tag_counts: Vec<(String, usize)>,
    /// Focus for the shell itself.
    ///
    /// GPUI dispatches key events along the focus path, so with nothing focused
    /// the Android back key reached the window and went nowhere. Focusing the
    /// root gives it a path to travel.
    focus: FocusHandle,
    /// Set when the shell should take focus back on the next render.
    refocus: bool,
    /// Whether rows are being picked rather than opened.
    selecting: bool,
    /// The notes picked by tapping rows while `selecting`.
    selection: Vec<NoteId>,
    /// Row bounds recorded while painting, for hit-testing a long press.
    row_hits: RowHits,
    /// Set by a long press so the click that follows does not open the note.
    long_press_consumed: bool,
    /// How far the note screen has slid in: 0 is the list, 1 the note.
    ///
    /// The two screens are stacked during the transition and their own offsets
    /// are derived from this, so the motion is state, not a canned animation.
    nav: f32,
    /// Bumped to cancel a navigation animation a newer one interrupts.
    nav_gen: u64,
    /// How far the drawer is open, from 0 (closed) to 1 (fully open).
    ///
    /// The drawer tracks the finger during a swipe, so this is a position
    /// rather than a flag: it is set continuously while dragging and animated
    /// to 0 or 1 on release.
    drawer: f32,
    /// Where the drawer was when the current drag started, and how far the
    /// pan has travelled since. Both are in pixels.
    drag_origin: f32,
    drag_travel: f32,
    /// Whether a drawer drag is in progress.
    ///
    /// The release event carries a zero delta, so it cannot be matched against
    /// the movement that started the gesture; this flag is what tells the
    /// handler a drag is live and must settle.
    dragging_drawer: bool,
    /// Bumped to cancel a settle animation that a new drag interrupts.
    drawer_anim: u64,
    /// The row currently slid open, if any.
    swipe_row: Option<NoteId>,
    /// How far `swipe_row` has slid, in pixels, from 0 to `ROW_SWIPE_WIDTH`.
    swipe_offset: f32,
    /// Whether a row swipe is following the finger right now.
    ///
    /// Same reason as `dragging_drawer`: the release carries no delta, so this
    /// is what tells the handler a swipe is live and must settle.
    swipe_dragging: bool,
    /// Bumped to cancel a swipe settle that a new drag interrupts.
    swipe_anim: u64,
    counts: note_core::StatusCounts,
    search: Entity<InputState>,
    open: Option<OpenNote>,
    /// Whether the tag field is showing in the note header.
    tag_editing: bool,
    /// Whether the open note has edits that are not on disk yet.
    dirty: bool,
    /// The pending debounced write.
    save_task: Option<Task<()>>,
    toast: Option<(String, u64)>,
    toast_seq: u64,
    toast_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub fn new(
        store: NoteStore,
        notebooks: Vec<Notebook>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search notes"));
        let search_subscription = cx.subscribe_in(&search, window, |this, _, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.refresh(cx);
            }
        });

        let mut this = Self {
            store,
            notebooks,
            screen: Screen::List,
            mode: Mode::Preview,
            filter: NoteFilter::default(),
            scope: Scope::All,
            summaries: Vec::new(),
            rows: Vec::new(),
            has_more: false,
            notebook_counts: Vec::new(),
            tag_counts: Vec::new(),
            focus: cx.focus_handle(),
            refocus: true,
            selecting: false,
            selection: Vec::new(),
            row_hits: Rc::new(RefCell::new(Vec::new())),
            long_press_consumed: false,
            nav: 0.0,
            nav_gen: 0,
            drawer: 0.0,
            drag_origin: 0.0,
            drag_travel: 0.0,
            dragging_drawer: false,
            drawer_anim: 0,
            swipe_row: None,
            swipe_offset: 0.0,
            swipe_dragging: false,
            swipe_anim: 0,
            counts: note_core::StatusCounts::default(),
            search,
            open: None,
            tag_editing: false,
            dirty: false,
            save_task: None,
            toast: None,
            toast_seq: 0,
            toast_task: None,
            _subscriptions: vec![search_subscription],
        };
        this.refresh(cx);
        // Not focused here: the root element does not exist until the first
        // render, so `render` takes focus once it does.
        let _ = window;
        this
    }
}

impl Workspace {
    /// Eased progress of a time-based animation.
    ///
    /// Progress is derived from the clock rather than from a step count: when
    /// a frame is late, a step-based loop stretched the animation (and read as
    /// lag) instead of simply drawing the next frame further along.
    fn animation_progress(start: std::time::Instant, duration_ms: u64) -> (f32, bool) {
        let elapsed = start.elapsed().as_secs_f32() * 1000.0;
        let t = (elapsed / duration_ms as f32).clamp(0.0, 1.0);
        // Ease-out: leaves the finger at speed and settles softly.
        (1.0 - (1.0 - t).powi(3), t >= 1.0)
    }

    /// A date bucket for the list's section headers.
    ///
    /// Grouping is by age rather than by calendar day: notes are stored in UTC
    /// with second precision, and "Today / Yesterday" reads the way a person
    /// thinks about a recent note without needing a timezone database.
    fn age_bucket(updated: shared::Timestamp, now_unix: i64) -> &'static str {
        let age = now_unix - updated.unix();
        match age {
            i64::MIN..=86_400 => "Today",
            86_401..=172_800 => "Yesterday",
            172_801..=604_800 => "Previous 7 days",
            604_801..=2_592_000 => "Previous 30 days",
            _ => "Older",
        }
    }
}

impl Workspace {
    /// A section header between date groups.
    fn group_header(label: &str, cx: &App) -> AnyElement {
        div()
            .w_full()
            .px_4()
            .pt_4()
            .pb_2()
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(cx.theme().muted_foreground)
            .child(label.to_string())
            .into_any_element()
    }
}

impl Workspace {
    /// The icon that stands for a status, matching the desktop list.
    ///
    /// A shape as well as a color: the four states stay distinguishable for
    /// someone who cannot separate the hues.
    fn status_icon(status: NoteStatus) -> IconName {
        match status {
            NoteStatus::Active => IconName::FileText,
            NoteStatus::OnHold => IconName::Clock,
            NoteStatus::Completed => IconName::CircleCheck,
            NoteStatus::Dropped => IconName::CircleX,
        }
    }
}

impl Workspace {
    /// Plays a haptic tick.
    ///
    /// A phone gives no other confirmation that a hold "took", so the gesture
    /// answers through touch. Failures are logged only: haptics are optional
    /// and must never break the interaction.
    fn haptic(feedback: gpui_mobile::packages::vibration::HapticFeedback) {
        if let Err(err) = gpui_mobile::packages::vibration::haptic_feedback(feedback) {
            log::debug!("haptic feedback unavailable: {err}");
        }
    }
}

impl Workspace {
    /// Shows a transient message above the content.
    ///
    /// The timer task must be owned by the workspace: an unowned task is
    /// dropped, and a dropped GPUI task is cancelled, so the toast would never
    /// clear.
    fn notify(&mut self, message: &str, cx: &mut Context<Self>) {
        log::info!("{message}");
        self.toast_seq += 1;
        let seq = self.toast_seq;
        self.toast = Some((message.to_string(), seq));

        self.toast_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(
                    shared::constants::TOAST_DURATION_MS,
                ))
                .await;
            this.update(cx, |this, cx| {
                // A newer toast owns the slot now; leave it alone.
                if this.toast.as_ref().is_some_and(|(_, id)| *id == seq) {
                    this.toast = None;
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
}

impl Render for Workspace {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.refocus) {
            _window.focus(&self.focus, cx);
        }

        // The bottom inset is *not* used as padding. It grows to the keyboard
        // height while the IME is open, and Android already shrinks the window
        // for the keyboard (`adjustResize`), so padding by it would double-count
        // and leave the view short after the keyboard closes.
        let (top, right, _bottom, left) = crate::safe_insets();

        // While a note is open both screens are drawn: the list sits behind,
        // nudged aside, and the note slides over it. Both offsets come from
        // `nav`, so an interrupted transition simply redraws at its new value.
        let nav = self.nav.clamp(0.0, 1.0);
        let viewport_width = f32::from(_window.viewport_size().width);

        let content: AnyElement = if self.screen == Screen::Note {
            let note = self.render_note(cx);
            let mut layers = div().relative().size_full();

            // The list is only drawn while the note is sliding over it. Leaving
            // it in place afterwards made it a live hit target behind the note:
            // a tap on empty preview space fell through and opened whatever row
            // was underneath.
            if nav < 0.999 {
                let list = self.render_list(cx);
                layers = layers.child(
                    div()
                        .absolute()
                        .size_full()
                        .left(px(-48.0 * nav))
                        .opacity(1.0 - 0.35 * nav)
                        .child(list),
                );
            }

            layers
                .child(
                    // `id` + `occlude` so nothing behind the note can be hit,
                    // even mid-transition.
                    div()
                        .id("note-screen")
                        .occlude()
                        .absolute()
                        .size_full()
                        .left(px(viewport_width * (1.0 - nav)))
                        .child(note),
                )
                .into_any_element()
        } else {
            self.render_list(cx)
        };

        let drawer = self.drawer.clamp(0.0, 1.0);

        // The drawer and its scrim live outside the safe-area padding, so they
        // can cover the full window while the panel itself pads for the bars.
        let mut root = div()
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .key_context("NoteApp")
            .on_key_down(
                cx.listener(|this, event: &gpui_kit::KeyDownEvent, _window, cx| {
                    this.on_back_key(event, cx);
                }),
            )
            .bg(cx.theme().background)
            .child(
                div()
                    .size_full()
                    .pt(px(top))
                    .pr(px(right))
                    .pl(px(left))
                    .child(content),
            );

        if drawer > 0.0 {
            // The panel is offset by its own width: at 0 it sits fully off the
            // left edge, at 1 fully on screen. It moves with the finger.
            let panel = self.render_drawer((top, right, 0.0, left), cx);
            let offset = -DRAWER_WIDTH * (1.0 - drawer);

            root = root
                .child(
                    // Scrim: dims the list and closes the drawer on tap.
                    div()
                        .id("drawer-scrim")
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .bg(hsla(0.0, 0.0, 0.0, 0.35 * drawer))
                        // Without occlusion the tap falls through to the list
                        // and opens whatever note sits under the finger.
                        .occlude()
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close_drawer(cx))),
                )
                .child(
                    // Full height on purpose: the panel's own background covers
                    // the status-bar strip, and only its contents are padded.
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(offset))
                        .w(px(DRAWER_WIDTH))
                        .child(panel),
                );
        }

        // A canvas is the only place element drawing may register a window
        // listener, and the swipe is a window-level gesture: the touch may
        // start anywhere on the list, not on a particular child.
        root.child(
            canvas(|_, _, _| (), {
                // The entity is captured once here: the paint callback must
                // be `'static`, so it cannot reach into `render`'s context.
                let view = cx.entity();
                move |_, _, window, _cx| {
                    let press_view = view.clone();
                    window.on_mouse_event(move |event: &LongPressEvent, _phase, _window, cx| {
                        press_view.update(cx, |this, cx| {
                            this.on_long_press(event, cx);
                        });
                    });

                    let scroll_view = view.clone();
                    window.on_mouse_event(move |event: &ScrollEvent, _phase, window, cx| {
                        scroll_view.update(cx, |this, cx| {
                            this.on_horizontal_swipe(event, window, cx);
                        });
                    });
                }
            })
            .absolute()
            .size_full(),
        )
    }
}
