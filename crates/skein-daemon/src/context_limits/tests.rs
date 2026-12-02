use super::*;

fn rule(pattern: &str, limit: u64, body: Option<&str>) -> ContextLimitRule {
    ContextLimitRule {
        pattern: pattern.to_owned(),
        limit,
        body: body.map(str::to_owned),
    }
}

#[test]
fn glob_cases() {
    assert!(glob_match("director-*", "director-opus"));
    assert!(!glob_match("director-*", "orchestrator-fable"));
    assert!(glob_match("director-*", "director-"));
    assert!(glob_match("*", "anything"));
    assert!(glob_match("a?c", "abc"));
    assert!(!glob_match("a?c", "ac"));
    assert!(!glob_match("a?c", "abbc"));
    assert!(glob_match("build", "build"));
    assert!(!glob_match("build", "builder"));
    assert!(!glob_match("Build", "build"));
    assert!(glob_match("*-opus-*", "director-opus-4"));
    assert!(glob_match("a*b*c", "aXbYbZc"));
    assert!(!glob_match("a*b", "abc"));
    assert!(!glob_match("", "x"));
    assert!(glob_match("", ""));
    assert!(glob_match("日?", "日本"));
}

#[test]
fn resolve_first_match_wins() {
    let rules = [rule("director-*", 300, None), rule("*", 100, None)];
    let a = resolve(Some("director-opus"), &rules, Some(50));
    assert_eq!(a.limit, Some(300));
    assert_eq!(a.source, LimitSource::Pattern("director-*".to_owned()));
    let b = resolve(Some("build"), &rules, Some(50));
    assert_eq!(b.limit, Some(100));
}

#[test]
fn resolve_falls_back_to_default() {
    let rules = [rule("director-*", 300, Some("x"))];
    for agent in [Some("build"), None, Some("  ")] {
        let a = resolve(agent, &rules, Some(50));
        assert_eq!(a.limit, Some(50));
        assert_eq!(a.source, LimitSource::Default);
        assert_eq!(a.body, None);
    }
    assert_eq!(resolve(None, &[], None).limit, None);
}

#[test]
fn resolve_blank_pattern_never_matches_and_blank_body_is_none() {
    let rules = [rule("  ", 1, None), rule("*", 2, Some("  "))];
    let a = resolve(Some("x"), &rules, None);
    assert_eq!(a.limit, Some(2));
    assert_eq!(a.body, None);
    let rules = [rule("*", 2, Some("hi {agent}"))];
    assert_eq!(
        resolve(Some("x"), &rules, None).body.as_deref(),
        Some("hi {agent}")
    );
}

#[derive(serde::Deserialize)]
struct ResolveCase {
    name: String,
    agent: Option<String>,
    rules: Vec<ContextLimitRule>,
    default: Option<u64>,
    limit: Option<u64>,
}

/// The same table the frontend's vitest runs (`app/src/contextLimits.test.ts`),
/// so the two resolvers cannot drift.
#[test]
fn resolve_matches_shared_cases() {
    let cases: Vec<ResolveCase> =
        serde_json::from_str(include_str!("resolve_cases.json")).expect("parse resolve_cases.json");
    assert!(!cases.is_empty());
    for case in cases {
        let got = resolve(case.agent.as_deref(), &case.rules, case.default);
        assert_eq!(got.limit, case.limit, "case: {}", case.name);
    }
}
