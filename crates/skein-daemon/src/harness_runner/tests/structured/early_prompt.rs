//! A prompt sent while a structured start is still in progress (#956): the
//! real delivery worker's gate refuses it, nothing reaches the adapter or the
//! update stream, and the same prompt sent once the session is up goes out
//! exactly once (through the port: see the note below). The caller keeps the text; nothing queues it.

use std::sync::mpsc;

use super::stream::{labels, watch};
use super::*;
use crate::prompt_delivery::RefusalCode;

#[test]
fn a_prompt_sent_before_the_session_is_ready_is_refused_and_not_remembered() {
    let (fx, state) = structured_fixture();
    let seen = watch(&fx);
    let (in_start, entered) = mpsc::channel::<()>();
    let (go, released) = mpsc::channel::<()>();
    let released = Mutex::new(released);
    fx.runner().pause_points.lock().insert(
        "before_structured_start",
        Arc::new(move || {
            in_start.send(()).unwrap();
            released.lock().recv().unwrap();
        }),
    );
    let runner = Arc::clone(fx.runner());
    std::thread::scope(|s| {
        let starting = s.spawn(|| runner.reconcile_now());
        entered.recv().unwrap();

        // The start is held: no session exists yet. This is the entry the
        // `harness_send_prompt` request uses, through the daemon's worker.
        let refused = fx
            .daemon
            .delivery
            .send_manual("h1", "fix it", Vec::new())
            .expect_err("no session yet");
        assert_eq!(refused.code, RefusalCode::NotReady);
        assert_eq!(refused.reason, "this harness's session isn't ready yet");
        assert_eq!(state.handles.lock().len(), 0, "no adapter session exists");
        assert!(
            labels(&seen).is_empty(),
            "no user_message_chunk was published: {:?}",
            labels(&seen)
        );

        go.send(()).unwrap();
        starting.join().unwrap();
    });
    // Released: nothing replays the refused prompt on its own.
    assert!(state.handle(0).prompts.lock().is_empty());
    assert_eq!(labels(&seen), ["started adapter-1"]);

    // The fixture has no resource bundle, so the gate would now answer
    // `NotInjected`; the second send goes through the delivery port, which is
    // what the deliverer calls once the gate has passed.
    let port: &dyn StructuredPort = &**fx.runner();
    assert!(port.send_prompt("h1", "fix it", Vec::new()));
    assert_eq!(*state.handle(0).prompts.lock(), ["fix it"]);
    assert_eq!(labels(&seen), ["started adapter-1", "user fix it"]);
}
