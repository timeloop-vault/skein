//! The Tauri `setup()` hook and everything it brings up, in the order it
//! must run. Order is behaviour here: logging first (so the rest can log),
//! the Windows toast registration right after it, then state, servers,
//! the window, and the macOS menu last.
//!
//! Construction order (#800), after logging and the toast registration:
//! 1. updater proxy init (reads the app data dir)
//! 2. the daemon connection (`connect`): `SocketAgentCalls`, the supervisor
//!    and its `Link`, all managed; the connect to `skeind` (started when none
//!    runs) is started and setup waits for it up to 10 s, then goes on
//! 3. window, 4. open request (needs the managed `Link`), 5. menu, 6. perf
//!
//! The daemon runs in its own process (`skeind`); this app holds no daemon
//! state of its own beyond the link, so step 2 never fails setup.
//!
//! Where things are:
//! - `logging` — the daily-rotating file log plus stderr, and `LogGuard`
//! - `connect` — manages the link and supervisor and starts the connect
//! - `window` — product name and window chrome
//! - `menu` — the macOS app menu and its `on_menu_event` handler

mod connect;
mod logging;
mod menu;
mod window;

use tauri::Manager;

pub(crate) use skein_daemon::tls::install_rustls_provider;

pub(crate) use menu::on_menu_event;
pub(crate) use window::{MAIN_LABEL, on_window_event, raise_main_window};

/// The body of `.setup(...)`.
pub(crate) fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    logging::init(app)?;

    // #155: registers Skein's unpackaged-build AUMID and COM
    // toast activator on Windows so a notification click
    // reaches it from Action Center or a cold `-Embedding`
    // launch, not only while the banner itself is on screen.
    // A no-op on every other OS. Needs only the app handle
    // (config, its own app-data dir for the icon) — placed as
    // early in `setup()` as that allows, right after logging
    // comes up, because a cold `-Embedding` launch blocks on
    // this registration with a timeout rather than waiting
    // behind the DB open and agent-API bind below.
    // Best-effort — see `os_notify::init` — never aborts
    // startup.
    crate::os_notify::init(app.handle());

    // #614: the updater plugin's client hook reads this global.
    crate::updater_proxy::init(&app.path().app_data_dir()?);
    connect::daemon(app);
    // #992: the design preview forwarder for remote rooms. Managed now, the
    // loopback server binds on first use (a bind failure is that command's
    // error, never a failed start); the hosts service forgets a removed
    // host's tokens through it, so it comes before `hosts::app::init`.
    app.manage(std::sync::Arc::new(
        crate::design_forward::DesignForward::default(),
    ));
    crate::hosts::app::init(app)?;

    let product_name = window::product_name(app);
    window::configure(app, &product_name)?;

    // Epic #255: a folder this process was launched with, and
    // `<scheme>://open` links from now on. After the window
    // exists, since a link raises it.
    crate::open_request::init(app);

    menu::build(app, &product_name)?;

    // #639: host main-thread lag, shown in the perf summary line.
    crate::perf_load::start();
    crate::perf_main_lag::start(app.handle().clone());

    Ok(())
}
