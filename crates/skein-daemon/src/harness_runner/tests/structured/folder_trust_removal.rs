//! Removing a folder from Skein's record (#1134): a running session is left
//! alone, and the next start asks again unless Claude's own record still
//! trusts the folder. The removal goes through the dispatcher.

use skein_proto::Request;
use skein_proto::folder_trust::FolderTrustState;
use skein_proto::request::StructuredRequest;

use super::folder_trust::{Trust, claude_trusts, report, temp_root, trust_fixture, work};
use super::folder_trust_start::marker;
use super::stream::{labels, watch};
use super::*;
use crate::dispatch::Dispatcher;
use crate::structured::trust::key_of;

/// A session started on Skein's record, which is then removed.
fn started_then_removed() -> Trust {
    let t = trust_fixture(work);
    let token = report(&t).token;
    t.fx.runner()
        .structured_folder_trust_accept("h1", &token, "local")
        .unwrap();
    assert!(t.fx.runner().structured_live("h1"));

    let key = key_of(&work(&temp_root(&t.fx)));
    let dispatcher = Arc::new(Dispatcher::from_daemon(&t.fx.daemon));
    let request = Request::Structured(StructuredRequest::TrustedFolderRemove { key });
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(dispatcher.dispatch(request, None))
        .unwrap();
    assert_eq!(t.fx.runner().db.folder_trust_list().unwrap().len(), 0);
    t
}

#[test]
fn a_removal_leaves_the_session_running_and_the_next_start_asks_again() {
    let t = started_then_removed();
    t.fx.runner().reconcile_now();
    assert!(t.fx.runner().structured_live("h1"));
    assert_eq!(t.state.stops(0), 0);
    assert_eq!(t.state.starts(), 1);

    let seen = watch(&t.fx);
    restart(&t.fx);
    t.fx.runner().reconcile_now();
    assert_eq!(t.state.starts(), 1, "no second session");
    assert!(!t.fx.runner().structured_live("h1"));
    let why = t.fx.runner().structured_start_error("h1").expect("refused");
    let seen = labels(&seen);
    assert!(
        seen.contains(&marker(&why, Some("folder_untrusted"))),
        "{seen:?}"
    );

    let found = report(&t);
    assert_eq!(found.state, FolderTrustState::Untrusted);
    assert_ne!(found.token, "");
}

#[test]
fn after_a_removal_claudes_own_record_still_lets_a_start_proceed() {
    let t = started_then_removed();
    claude_trusts(&t.config, &work(&temp_root(&t.fx)));

    restart(&t.fx);
    t.fx.runner().reconcile_now();
    assert_eq!(t.fx.runner().structured_start_error("h1"), None);
    assert_eq!(t.state.starts(), 2);
    assert!(t.fx.runner().structured_live("h1"));
}
