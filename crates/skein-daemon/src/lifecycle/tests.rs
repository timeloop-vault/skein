//! The stop signal (#798): who may ask, what the listener hears.

use std::time::Duration;

use super::Lifecycle;

#[test]
fn a_stop_with_no_listener_is_refused() {
    let lifecycle = Lifecycle::new();
    let err = lifecycle.request_stop("test").unwrap_err();
    assert_eq!(
        err,
        "this daemon is embedded in the app and cannot be stopped by request"
    );
    assert!(!lifecycle.is_stopping());
}

#[tokio::test]
async fn a_stop_resolves_the_listener_with_its_reason() {
    let lifecycle = Lifecycle::new();
    let mut listener = lifecycle.listen();
    assert!(!lifecycle.is_stopping());
    lifecycle.request_stop("because").unwrap();
    assert!(lifecycle.is_stopping());
    let reason = tokio::time::timeout(Duration::from_secs(5), listener.requested())
        .await
        .expect("the listener resolves");
    assert_eq!(reason, "because");
}

#[tokio::test]
async fn a_stop_made_before_the_await_is_not_lost() {
    let lifecycle = Lifecycle::new();
    let mut listener = lifecycle.listen();
    lifecycle.request_stop("early").unwrap();
    // The first await comes after the request; and a second listener, made
    // later still, hears it too.
    assert_eq!(listener.requested().await, "early");
    let mut late = lifecycle.listen();
    assert_eq!(late.requested().await, "early");
}

#[tokio::test]
async fn the_listener_waits_until_asked() {
    let lifecycle = Lifecycle::new();
    let mut listener = lifecycle.listen();
    let waited = tokio::time::timeout(Duration::from_millis(100), listener.requested()).await;
    assert!(waited.is_err(), "nothing was requested");
}

#[tokio::test]
async fn a_dropped_lifecycle_releases_the_listener() {
    let lifecycle = Lifecycle::new();
    let mut listener = lifecycle.listen();
    drop(lifecycle);
    assert_eq!(listener.requested().await, "daemon dropped");
}
