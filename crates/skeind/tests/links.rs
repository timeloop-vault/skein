//! `--link-scheme` reaches the agent API of the real binary (#1093): the room
//! and harness listings carry `url` with it, and none without it.

mod common;

use std::path::Path;
use std::time::Instant;

use common::{
    Daemon, READY_LIMIT, connect_when_ready, create_room, identifier, shell_room, stop_cleanly,
};
use serde_json::Value;
use skein_proto::wire::Endpoint;

/// Where the shell harness writes its agent API URL and token.
const API_FILE: &str = "api.env";

/// [`shell_room`] whose harness records how to reach the agent API, inside
/// the throwaway `work` dir. The `end` line marks a complete file.
fn api_room(work: &Path) -> Value {
    #[cfg(windows)]
    let cmd = [
        "powershell",
        "-NoProfile",
        "-Command",
        "@($env:SKEIN_REVIEW_URL, $env:SKEIN_REVIEW_TOKEN, 'end') | Set-Content api.env; \
         Start-Sleep 120",
    ];
    #[cfg(not(windows))]
    let cmd = [
        "sh",
        "-c",
        "printf '%s\\n' \"$SKEIN_REVIEW_URL\" \"$SKEIN_REVIEW_TOKEN\" end > api.env; \
         exec sleep 120",
    ];
    let mut room = shell_room(work);
    room["harnesses"][0]["cmd"] = serde_json::json!(cmd);
    room
}

/// The API base URL and the room's token. Never print the token.
async fn api_access(work: &Path) -> (String, String) {
    let deadline = Instant::now() + READY_LIMIT;
    loop {
        if let Ok(text) = std::fs::read_to_string(work.join(API_FILE)) {
            let lines: Vec<&str> = text.lines().collect();
            if let [url, token, "end"] = lines[..] {
                let base = url.strip_suffix("/mcp").expect("an /mcp URL");
                assert!(!token.is_empty(), "the harness got no token");
                return (base.to_owned(), token.to_owned());
            }
        }
        assert!(
            Instant::now() < deadline,
            "the shell never wrote {API_FILE}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

async fn get(client: &reqwest::Client, url: String, token: &str) -> Value {
    let response = client
        .get(url)
        .bearer_auth(token)
        .timeout(common::STEP)
        .send()
        .await
        .expect("agent API request");
    let status = response.status();
    let body = response.text().await.expect("agent API body");
    assert!(status.is_success(), "{status}: {body}");
    serde_json::from_str(&body).expect("JSON")
}

/// Starts skeind with `extra`, and returns the one room and the one harness as
/// `list_rooms` and `list_harnesses` report them.
async fn listed(test: &str, extra: &[&str]) -> (Value, Value) {
    let data = tempfile::TempDir::new().unwrap();
    let work = tempfile::TempDir::new().unwrap();
    let identifier = identifier(test);
    let endpoint = Endpoint::for_profile(&identifier, data.path());
    let mut daemon =
        Daemon::start_without_env(&identifier, data.path(), extra, &["SKEIND_LINK_SCHEME"]);
    let client = connect_when_ready(&endpoint, &mut daemon).await;
    create_room(&client, api_room(work.path())).await;
    let (base, token) = api_access(work.path()).await;

    // reqwest is built without a crypto provider of its own.
    skein_daemon::tls::install_rustls_provider();
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let rooms = get(&http, format!("{base}/api/rooms"), &token).await;
    let harnesses = get(&http, format!("{base}/api/harnesses"), &token).await;
    stop_cleanly(&client, &mut daemon).await;

    let room = rooms["rooms"][0].clone();
    let harness = harnesses["harnesses"][0].clone();
    assert_eq!(room["room_id"], "r1", "{rooms}");
    assert_eq!(harness["harness_id"], "h1", "{harnesses}");
    (room, harness)
}

#[tokio::test]
async fn a_link_scheme_puts_urls_on_rooms_and_harnesses() {
    let (room, harness) = listed("links", &["--link-scheme", "skein-test"]).await;
    let url = room["url"].as_str().expect("a room url");
    assert!(url.starts_with("skein-test://room/r1?daemon="), "{url}");
    let url = harness["url"].as_str().expect("a harness url");
    assert!(url.starts_with("skein-test://room/r1?daemon="), "{url}");
    assert!(url.ends_with("&harness=h1"), "{url}");
}

#[tokio::test]
async fn without_a_link_scheme_there_are_no_urls() {
    let (room, harness) = listed("nolinks", &[]).await;
    assert!(room.get("url").is_none(), "{room}");
    assert!(harness.get("url").is_none(), "{harness}");
}
