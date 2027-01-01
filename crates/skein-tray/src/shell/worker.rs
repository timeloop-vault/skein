//! The background thread: owns a tokio runtime and the daemon session.

use skein_proto::wire::Endpoint;
use skein_tray::session::{self, Command, Update};
use tao::event_loop::EventLoopProxy;
use tokio::sync::mpsc::UnboundedReceiver;

use super::{UserEvent, notify};

/// Starts the thread. It forwards every session update to the loop, or sends
/// [`UserEvent::Failed`] when the daemon cannot be reached.
pub fn spawn(
    endpoint: Endpoint,
    from: notify::Sender,
    commands: UnboundedReceiver<Command>,
    proxy: &EventLoopProxy<UserEvent>,
) {
    let spawned = std::thread::Builder::new()
        .name("skein-tray-session".into())
        .spawn({
            let proxy = proxy.clone();
            move || {
                // A panic unwinds past the disarm below and the guard tells the loop.
                let mut guard = FailOnDrop(Some(proxy.clone()));
                if let Err(e) = work(&endpoint, from, commands, &proxy) {
                    tracing::error!("{e}");
                    let _ = proxy.send_event(UserEvent::Failed);
                }
                guard.0 = None;
            }
        });
    if let Err(e) = spawned {
        tracing::error!("cannot start the session thread: {e}");
        let _ = proxy.send_event(UserEvent::Failed);
    }
}

/// Sends [`UserEvent::Failed`] when dropped while armed (a panic in the
/// session thread); setting the proxy to `None` disarms it.
struct FailOnDrop(Option<EventLoopProxy<UserEvent>>);

impl Drop for FailOnDrop {
    fn drop(&mut self) {
        if let Some(proxy) = self.0.take() {
            tracing::error!("the session thread panicked");
            let _ = proxy.send_event(UserEvent::Failed);
        }
    }
}

fn work(
    endpoint: &Endpoint,
    from: notify::Sender,
    commands: UnboundedReceiver<Command>,
    proxy: &EventLoopProxy<UserEvent>,
) -> Result<(), String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("cannot start the runtime: {e}"))?;
    rt.block_on(async {
        let client = session::connect(endpoint)
            .await
            .map_err(|e| e.to_string())?;
        let proxy = proxy.clone();
        session::run(
            client,
            session::POLL,
            commands,
            move |update| match update {
                Update::Notify(notice) => notify::send(notice, from.clone(), proxy.clone()),
                update => {
                    let _ = proxy.send_event(UserEvent::Update(update));
                }
            },
        )
        .await;
        Ok(())
    })
}
