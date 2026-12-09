//! note-app desktop entry point.

mod app;
mod prefs;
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

    if let Err(err) = note_core::sample::populate_if_empty(&mut store) {
        tracing::warn!("failed to seed sample notes: {err}");
    }

    let notebooks = store.notebooks().unwrap_or_default();

    // Load the emoji and language tables before the window opens: building them
    // takes milliseconds, and doing it lazily showed up as lag the first time
    // the `:emoji` or fence menu appeared.
    note_core::emoji::warm_up();
    note_core::language::warm_up();

    // A real HTTP client so the link-paste menu can fetch a page title in the
    // background. GPUI defaults to a no-op client that never reaches the network.
    let http_client = reqwest_client::ReqwestClient::user_agent("note-app")
        .expect("failed to create the HTTP client");

    application()
        .with_assets(gpui_kit::assets::AllAssets)
        .with_http_client(std::sync::Arc::new(http_client))
        // On macOS GPUI defaults to quitting only on an explicit request, so
        // closing the window leaves the app running with no window — and then
        // `Cmd+Q` has no window to reach. Quit when the window closes instead.
        .with_quit_mode(QuitMode::LastWindowClosed)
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

            // Autosave is debounced, so quitting during the quiet window would
            // drop the last keystrokes. `on_app_quit` fires on both `Cmd+Q` and
            // a last-window close, whereas the window-closed observers are
            // skipped when `shutdown` tears the windows down.
            cx.on_app_quit(move |cx| {
                workspace.update(cx, |workspace, cx| workspace.flush_open(cx));
                async {}
            })
            .detach();
        });
}
