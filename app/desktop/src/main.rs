//! note-app desktop entry point.

mod app;
mod prefs;
mod seed;
mod state;
mod suggestion;
mod theme;
mod views;

use gpui_kit::component::TitleBar;
use gpui_kit::*;

use note_core::NoteStore;
use shared::AppPaths;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,gpui=warn,taffy=warn".into()),
        )
        .init();

    let paths = match AppPaths::resolve() {
        Ok(paths) => paths,
        Err(err) => {
            eprintln!("Cannot resolve data directory: {err}");
            std::process::exit(1);
        }
    };

    let mut store = match NoteStore::open(paths) {
        Ok(store) => store,
        Err(err) => {
            eprintln!("Cannot open note store: {err}");
            std::process::exit(1);
        }
    };

    if let Err(err) = seed::populate_if_empty(&mut store) {
        tracing::warn!("failed to seed sample notes: {err}");
    }

    let notebooks = store.notebooks().unwrap_or_default();

    // Load the emoji table before the window opens: building it takes a couple
    // of milliseconds, and doing it lazily showed up as lag the first time the
    // `:emoji` menu appeared.
    note_core::emoji::warm_up();

    application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            init(cx);
            theme::init(cx);
            prefs::bind_keys(cx);
            state::install(store, notebooks, cx);

            let bounds = Bounds::centered(None, size(px(1280.), px(820.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitleBar::title_bar_options()),
                app_owns_titlebar_drag: true,
                ..Default::default()
            };

            let (_, workspace) = open_window(options, cx, |window, cx| {
                cx.new(|cx| state::Workspace::new(window, cx))
            })
            .expect("failed to open window");

            // Autosave is debounced, so a close during the quiet window would
            // drop the last keystrokes. Write them out before the window goes.
            cx.on_window_closed(move |cx, _window_id| {
                workspace.update(cx, |workspace, cx| workspace.flush_open(cx));
            })
            .detach();
        });
}
