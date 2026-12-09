//! note-app mobile shell.
//!
//! The UI is the same `Workspace` view the desktop shell renders; only the host
//! differs. iOS and Android cannot share the desktop entry point because GPUI
//! excludes `gpui_platform` on those targets: the host owns the window, the GPU
//! surface, and the event loop, and hands GPUI a platform via
//! `Application::with_platform`.
//!
//! Platform notes:
//!
//! - **Android** — `android-activity` calls [`android_main`] from the `.so`.
//!   Windows arrive as `MainEvent::InitWindow`, so the application callback is
//!   deferred until a native surface exists (`init_platform` + `run_event_loop`).
//! - **iOS** — UIKit owns the window. `gpui_ios.h`/`Embedding.h` call
//!   [`gpui_ios_register_app`] to install the Rust root view, then
//!   `gpui_ios_run_demo` to start the run loop.
//!
//! Neither path uses `gpui_kit::application()`; that export is desktop-only.

#![cfg_attr(target_os = "ios", allow(unsafe_code))]

pub mod theme;
pub mod workspace;

// Everything below builds the app on a device. On a host build (docs, CI,
// `cargo test` on the desktop workspace) the platform modules are excluded and
// the crate is an empty library with no entry points.
#[cfg(any(target_os = "ios", target_os = "android"))]
use std::path::PathBuf;

#[cfg(any(target_os = "ios", target_os = "android"))]
use gpui_kit::*;
#[cfg(any(target_os = "ios", target_os = "android"))]
use note_core::NoteStore;
#[cfg(any(target_os = "ios", target_os = "android"))]
use shared::AppPaths;

/// Resolves the data root inside the app sandbox.
///
/// `shared::AppPaths::resolve()` uses `directories`, which returns nothing on
/// iOS or Android. Both platforms give the app one writable documents
/// directory, which is where the notes folder, trash, assets, and index go —
/// the same layout the desktop uses under its data directory.
#[cfg(any(target_os = "ios", target_os = "android"))]
fn data_root() -> Result<PathBuf, String> {
    if let Some(dir) = std::env::var_os(shared::DATA_DIR_ENV) {
        return Ok(PathBuf::from(dir));
    }
    gpui_mobile::packages::path_provider::documents_directory().map(|dir| dir.join("note-app"))
}

/// Returns the safe-area insets as logical pixels: `(top, right, bottom, left)`.
///
/// The two platforms expose different shapes, and neither is what the pure
/// `gpui_mobile::safe_area_insets()` helper looks like from a caller's side:
/// that one is iOS-only and returns zeros on Android, while the Android window
/// reports *physical* pixels. Using either raw put content under the status bar.
///
/// Host builds (docs, `cargo check` on the desktop) have no window to ask, so
/// they get zero insets. `safe_insets` is still compiled there because the
/// workspace view renders on every target.
fn safe_insets() -> (f32, f32, f32, f32) {
    #[cfg(target_os = "ios")]
    {
        gpui_mobile::safe_area_insets()
    }
    #[cfg(target_os = "android")]
    {
        gpui_mobile::android::jni::platform()
            .and_then(|platform| platform.primary_window())
            .map(|window| {
                let insets = window.safe_area_insets_logical();
                (insets.top, insets.right, insets.bottom, insets.left)
            })
            .unwrap_or((0.0, 0.0, 0.0, 0.0))
    }
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    {
        (0.0, 0.0, 0.0, 0.0)
    }
}

/// Opens the store and renders the workspace.
///
/// Returns `None` when storage cannot be initialised; the shell shows the error
/// instead of opening an empty notebook, because silently creating a second
/// data directory would hide the notes already on the device.
#[cfg(any(target_os = "ios", target_os = "android"))]
fn open_workspace(cx: &mut App) -> Option<Entity<crate::workspace::Workspace>> {
    let root = match data_root() {
        Ok(root) => root,
        Err(err) => {
            log::error!("cannot resolve the data directory: {err}");
            return None;
        }
    };

    let mut store = match NoteStore::open(AppPaths::at(root)) {
        Ok(store) => store,
        Err(err) => {
            log::error!("cannot open the note store: {err}");
            return None;
        }
    };

    if let Err(err) = note_core::sample::populate_if_empty(&mut store) {
        log::warn!("failed to seed sample notes: {err}");
    }

    let notebooks = store.notebooks().unwrap_or_default();

    // Built before the first window paints: both tables cost milliseconds, and
    // building them lazily showed up as lag the first time the `:emoji` or
    // fence menu opened.
    note_core::emoji::warm_up();
    note_core::language::warm_up();

    crate::theme::init(cx);

    let (_, workspace) = open_window(WindowOptions::default(), cx, |window, cx| {
        cx.new(|cx| crate::workspace::Workspace::new(store, notebooks, window, cx))
    })
    .expect("failed to open the mobile window");

    Some(workspace)
}

// ── Android ─────────────────────────────────────────────────────────────────

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("note-app"),
    );

    // Routes panics to logcat instead of aborting without a trace.
    gpui_mobile::android::jni::install_panic_hook();
    log::info!("android_main: entered");

    // Stores the AndroidApp globally and builds the AndroidPlatform.
    let _platform = gpui_mobile::android::jni::init_platform(&app);

    let Some(shared) = gpui_mobile::android::jni::shared_platform() else {
        log::error!("android_main: shared_platform() returned None — aborting");
        return;
    };

    // `Platform::run` blocks and drives the native event loop. The callback
    // runs once `InitWindow` has delivered a native surface, so
    // `cx.open_window` finds the window the system already created.
    // `Icon` draws through the application's asset source; without one the
    // sidebar rows render their labels but no glyphs. `with_assets` is the
    // builder hook mobile hosts have, since `gpui_kit::application()` is
    // desktop-only.
    Application::with_platform(shared.into_rc())
        .with_assets(gpui_kit::assets::AllAssets)
        .run(|cx: &mut App| {
            gpui_kit::init(cx);
            let _ = open_workspace(cx);
            cx.activate(true);
        });

    log::info!("android_main: event loop exited");
}

// ── iOS ─────────────────────────────────────────────────────────────────────

/// Installs the Rust root view with the GPUI iOS platform.
///
/// Called from the Swift host before `gpui_ios_run_demo()`. The platform defers
/// this callback until the GPUI application exists, so it is the place to
/// initialise kit and open the window.
#[cfg(target_os = "ios")]
#[unsafe(no_mangle)]
pub extern "C" fn gpui_ios_register_app() {
    let _ = log::set_logger(&NsLogLogger);
    log::set_max_level(log::LevelFilter::Info);
    std::panic::set_hook(Box::new(|info| log::error!("GPUI PANIC: {info}")));

    gpui_mobile::ios::ffi::set_app_callback(Box::new(|cx: &mut App| {
        gpui_kit::init(cx);
        let _ = open_workspace(cx);
    }));
}

/// Entry point for the `main.rs` binary target.
#[cfg(target_os = "ios")]
pub fn ios_main() {
    gpui_ios_register_app();
    gpui_mobile::ios::ffi::run_app();
}

/// Routes Rust `log` records through NSLog, so they appear in the Xcode
/// console and `devicectl --console`.
#[cfg(target_os = "ios")]
struct NSLogLogger;

#[cfg(target_os = "ios")]
impl log::Log for NSLogLogger {
    fn enabled(&self, _metadata: &log::Metadata) -> bool {
        true
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            nslog(&format!(
                "[{}] {}: {}",
                record.level(),
                record.target(),
                record.args()
            ));
        }
    }

    fn flush(&self) {}
}

#[cfg(target_os = "ios")]
fn nslog(message: &str) {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    let c_message = std::ffi::CString::new(message).unwrap_or_default();
    let c_format = std::ffi::CString::new("%@").unwrap_or_default();
    unsafe {
        extern "C" {
            fn NSLog(format: *mut AnyObject, ...);
        }
        let text: *mut AnyObject = msg_send![class!(NSString), alloc];
        let text: *mut AnyObject = msg_send![text, initWithUTF8String: c_message.as_ptr()];
        let format: *mut AnyObject = msg_send![class!(NSString), alloc];
        let format: *mut AnyObject = msg_send![format, initWithUTF8String: c_format.as_ptr()];
        NSLog(format, text);
    }
}
