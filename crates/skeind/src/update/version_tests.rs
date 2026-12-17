use super::*;

fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

#[test]
fn normalize_accepts_with_and_without_v() {
    assert_eq!(normalize("v0.2.0").unwrap(), v("0.2.0"));
    assert_eq!(normalize("0.2.0").unwrap(), v("0.2.0"));
    assert_eq!(normalize("v0.3.0-rc.1").unwrap(), v("0.3.0-rc.1"));
}

#[test]
fn normalize_refuses_and_names_the_text() {
    for text in [
        "",
        "v",
        "garbage",
        "1.2",
        "vv1.2.3",
        "1.2.3+meta",
        "v1.2.3+abc",
    ] {
        let err = normalize(text).unwrap_err();
        assert!(err.contains(&format!("'{text}'")), "{err}");
    }
}

#[test]
fn decide_table() {
    use Decision::{Downgrade, Install, UpToDate};
    // (current, target, explicit, want)
    let cases = [
        ("0.5.11", "0.5.12", false, Install),
        ("0.5.12", "0.5.12", false, UpToDate),
        ("0.5.13", "0.5.12", false, Downgrade),
        ("0.5.12-dev+abc1234", "0.5.12", false, Install),
        ("0.5.12+abc1234", "0.5.12", false, UpToDate),
        ("0.5.12-dev+abc1234", "0.5.11", false, Downgrade),
        ("not a version", "0.5.12", false, Install),
        ("", "0.5.12", false, Install),
        ("0.5.11", "0.5.12", true, Install),
        ("0.5.12", "0.5.12", true, Install),
        ("0.5.13", "0.5.12", true, Install),
        ("0.5.12-dev+abc1234", "0.5.12", true, Install),
        ("not a version", "0.5.12", true, Install),
    ];
    for (current, target, explicit, want) in cases {
        assert_eq!(
            decide(current, &v(target), explicit),
            want,
            "{current} -> {target} explicit={explicit}"
        );
    }
}
