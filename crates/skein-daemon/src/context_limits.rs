//! Per-agent context limits (#843): pure rule matching, no settings I/O.

use serde::{Deserialize, Serialize};

/// One rule: a glob over the agent name, the limit it sets, and an
/// optional nudge text of its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextLimitRule {
    pub pattern: String,
    pub limit: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

/// Where an applied limit came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LimitSource {
    /// The global `context_threshold` (or none).
    Default,
    /// The pattern of the rule that matched.
    Pattern(String),
}

/// The limit that applies to one harness.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedLimit {
    pub limit: Option<u64>,
    pub source: LimitSource,
    /// The matched rule's body, only when it is not blank.
    pub body: Option<String>,
}

/// Whole-string, case-sensitive glob: `*` is any run (possibly empty),
/// `?` is exactly one char, everything else is literal.
#[must_use]
pub fn glob_match(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    let (mut pi, mut ni) = (0, 0);
    // Where the last `*` was, and the name index it currently swallows to.
    let mut star: Option<(usize, usize)> = None;
    while ni < n.len() {
        match p.get(pi) {
            Some('*') => {
                star = Some((pi, ni));
                pi += 1;
            }
            Some(&c) if c == '?' || c == n[ni] => {
                pi += 1;
                ni += 1;
            }
            _ => match star {
                Some((sp, sn)) => {
                    pi = sp + 1;
                    ni = sn + 1;
                    star = Some((sp, sn + 1));
                }
                None => return false,
            },
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

/// The first rule matching `agent` wins; no agent, or no match, is the
/// default limit. A blank pattern never matches.
#[must_use]
pub fn resolve(
    agent: Option<&str>,
    rules: &[ContextLimitRule],
    default_limit: Option<u64>,
) -> AppliedLimit {
    let default = AppliedLimit {
        limit: default_limit,
        source: LimitSource::Default,
        body: None,
    };
    let Some(agent) = agent.filter(|a| !a.trim().is_empty()) else {
        return default;
    };
    rules
        .iter()
        .find(|r| !r.pattern.trim().is_empty() && glob_match(&r.pattern, agent))
        .map_or(default, |r| AppliedLimit {
            limit: Some(r.limit),
            source: LimitSource::Pattern(r.pattern.clone()),
            body: r.body.clone().filter(|b| !b.trim().is_empty()),
        })
}

#[cfg(test)]
mod tests;
