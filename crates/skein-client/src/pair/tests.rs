use std::time::Duration;

use super::{PairError, map_answer};

mod loopback;

const CODE: &str = "CODE-secret-123";
const TOKEN: &str = "TOKEN-secret-456";

pub(super) fn ok_body() -> String {
    format!(r#"{{"deviceId":"dev-1","token":"{TOKEN}","daemonId":"daemon-1","hostName":"host-1"}}"#)
}

fn err(status: u16, retry_after: Option<&str>, body: &str) -> PairError {
    map_answer(status, retry_after, body.as_bytes()).unwrap_err()
}

#[test]
fn a_200_with_a_pair_response_is_the_response() {
    let r = map_answer(200, None, ok_body().as_bytes()).unwrap();
    assert_eq!(r.device_id, "dev-1");
    assert_eq!(r.token, TOKEN);
    assert_eq!(r.daemon_id, "daemon-1");
    assert_eq!(r.host_name, "host-1");
}

#[test]
fn a_200_with_an_unusable_body_is_a_protocol_fault() {
    for body in ["", "garbage", "{}", &format!(r#"{{"token":"{TOKEN}""#)] {
        assert!(
            matches!(err(200, None, body), PairError::Protocol(_)),
            "{body}"
        );
    }
}

#[test]
fn a_403_pairing_refused_is_refused() {
    assert!(matches!(
        err(403, None, r#"{"error":"pairing_refused"}"#),
        PairError::Refused
    ));
}

#[test]
fn a_403_with_another_body_is_a_server_error() {
    for body in ["", "nope", r#"{"error":"forbidden"}"#, r#"{"error":3}"#] {
        assert!(
            matches!(err(403, None, body), PairError::Server(403)),
            "{body}"
        );
    }
}

#[test]
fn a_400_invalid_name_is_invalid_name() {
    assert!(matches!(
        err(400, None, r#"{"error":"invalid_name"}"#),
        PairError::InvalidName
    ));
}

#[test]
fn any_other_400_is_a_bad_request() {
    for body in ["", "x", r#"{"error":"bad_json"}"#, "{}"] {
        assert!(
            matches!(err(400, None, body), PairError::BadRequest),
            "{body}"
        );
    }
}

#[test]
fn a_429_reads_its_retry_after() {
    let wait = |h: Option<&str>| match err(429, h, "") {
        PairError::RateLimited { retry_after } => retry_after,
        other => panic!("{other:?}"),
    };
    assert_eq!(wait(None), None);
    assert_eq!(wait(Some("7")), Some(Duration::from_secs(7)));
    assert_eq!(wait(Some(" 60 ")), Some(Duration::from_secs(60)));
    assert_eq!(wait(Some("garbage")), None);
    assert_eq!(wait(Some("-1")), None);
    assert_eq!(wait(Some("")), None);
}

#[test]
fn other_statuses_are_server_errors() {
    for status in [404, 500, 502, 503, 301] {
        assert!(
            matches!(err(status, None, ""), PairError::Server(s) if s == status),
            "{status}"
        );
    }
}

#[test]
fn mapped_errors_never_carry_the_code_or_the_token() {
    let leaky = format!(r#"{{"error":"{CODE} {TOKEN}"}}"#);
    let cases = [
        err(200, None, &leaky),
        err(200, None, &format!("{TOKEN}{CODE}")),
        err(403, None, &leaky),
        err(400, None, &leaky),
        err(429, Some(&format!("{CODE}{TOKEN}")), &leaky),
        err(500, None, &leaky),
    ];
    for e in cases {
        assert_no_secrets(&e);
    }
}

pub(super) fn assert_no_secrets(e: &PairError) {
    for text in [format!("{e}"), format!("{e:?}")] {
        assert!(!text.contains(CODE), "{text}");
        assert!(!text.contains(TOKEN), "{text}");
    }
}
