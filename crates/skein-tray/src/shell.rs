//! The OS shell: a tao event loop that owns the tray icon and the menu state.
//! Everything that decides anything is in the lib (`menu`, `state`); this is
//! the wiring, and no test creates it.

mod icon;
mod notify;
mod render;
mod worker;

use skein_proto::wire::Endpoint;
use skein_tray::args::Args;
use skein_tray::launch;
use skein_tray::link;
use skein_tray::menu::{self, Action, TrayState};
use skein_tray::session::{Command, Update};
use skein_tray::state::{self, Effect};
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::run_return::EventLoopExtRunReturn;
use tray_icon::menu::MenuEvent;
use tray_icon::{TrayIcon, TrayIconBuilder};

/// What the loop is told from other threads.
#[derive(Debug)]
pub enum UserEvent {
    Update(Update),
    /// A menu item was clicked, by its id.
    Menu(String),
    /// The daemon could not be reached.
    Failed,
}

/// Runs the shell until the daemon's socket closes (0) or it is unreachable (1).
pub fn run(args: &Args, endpoint: Endpoint) -> u8 {
    let mut event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    #[cfg(target_os = "macos")]
    {
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        event_loop.set_activation_policy(ActivationPolicy::Accessory);
    }
    tracing::info!("skein-tray started for {}", args.identifier);
    let proxy = event_loop.create_proxy();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new({
        let proxy = proxy.clone();
        move |e: MenuEvent| {
            let _ = proxy.send_event(UserEvent::Menu(e.id.0));
        }
    })));
    let (commands, receiver) = tokio::sync::mpsc::unbounded_channel();
    let from = notify::Sender::new(&args.identifier, &args.label);
    worker::spawn(endpoint, from, receiver, &proxy);

    let mut state = TrayState {
        label: args.label.clone(),
        running: None,
        notice: None,
        accept: None,
    };
    let mut tray: Option<TrayIcon> = None;
    let code = event_loop.run_return(|event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::NewEvents(StartCause::Init) => {
                tray = create(&state);
            }
            Event::UserEvent(UserEvent::Failed) => *flow = ControlFlow::ExitWithCode(1),
            Event::UserEvent(UserEvent::Update(update)) => match state::apply(&mut state, update) {
                Effect::Unchanged => {}
                Effect::Changed => refresh(tray.as_ref(), &state),
                Effect::Close => *flow = ControlFlow::ExitWithCode(0),
            },
            Event::UserEvent(UserEvent::Menu(id)) => {
                let action = Action::from_id(&id);
                if action.is_none() {
                    tracing::warn!("unknown menu id {id:?}");
                } else {
                    // A click means the notice was seen; the action may set a new one.
                    let mut dirty = state::clear_notice(&mut state) == Effect::Changed;
                    match action {
                        Some(Action::OpenSkein) => {
                            let url = link::open_url(&args.scheme);
                            let launch =
                                launch::plan(&args.app_exe, &url, cfg!(target_os = "macos"));
                            if let Err(e) = launch::spawn(&launch) {
                                tracing::warn!("could not open Skein: {e}");
                                let text = format!("Could not open Skein: {e}");
                                dirty |= state::set_notice(&mut state, text) == Effect::Changed;
                            }
                        }
                        Some(Action::StopDaemon) => {
                            let _ = commands.send(Command::Stop);
                        }
                        None => {}
                    }
                    if dirty {
                        refresh(tray.as_ref(), &state);
                    }
                }
            }
            _ => {}
        }
    });
    u8::try_from(code).unwrap_or(1)
}

/// Creates the icon; without one (no tray host) the helper keeps running.
fn create(state: &TrayState) -> Option<TrayIcon> {
    let built = (|| -> Result<TrayIcon, String> {
        let menu = render::menu(&menu::build(state)).map_err(|e| e.to_string())?;
        TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(menu::tooltip(state))
            .with_icon(icon::load()?)
            .build()
            .map_err(|e| e.to_string())
    })();
    match built {
        Ok(tray) => Some(tray),
        Err(e) => {
            tracing::warn!("no tray icon, running without one: {e}");
            None
        }
    }
}

/// Swaps in the menu and tooltip for `state`.
fn refresh(tray: Option<&TrayIcon>, state: &TrayState) {
    let Some(tray) = tray else { return };
    match render::menu(&menu::build(state)) {
        Ok(menu) => tray.set_menu(Some(Box::new(menu))),
        Err(e) => tracing::warn!("cannot build the menu: {e}"),
    }
    if let Err(e) = tray.set_tooltip(Some(menu::tooltip(state))) {
        tracing::warn!("cannot set the tooltip: {e}");
    }
}
