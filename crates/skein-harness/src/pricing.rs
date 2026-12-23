//! Price table: Anthropic API list prices per million tokens, loaded
//! from `pricing/pricing.toml` (embedded default, overridable with a
//! file of the same shape). Issue #258.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use serde::Deserialize;

use crate::claude::Usage;
use crate::opencode::Tokens;

const DEFAULT_TOML: &str = include_str!("pricing/pricing.toml");

static EMBEDDED: LazyLock<Pricing> = LazyLock::new(|| {
    Pricing::load(None).expect("the embedded pricing.toml parses (covered by a test)")
});

/// Why a price table could not be loaded.
#[derive(Debug, thiserror::Error)]
pub enum PricingError {
    #[error("read pricing file {}: {source}", path.display())]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("parse pricing toml: {0}")]
    Parse(#[from] toml::de::Error),
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Rate {
    pub input: f64,
    pub cache_write_5m: f64,
    pub cache_write_1h: f64,
    pub cache_read: f64,
    pub output: f64,
    /// Rates for requests whose prompt exceeds `above` tokens.
    #[serde(default)]
    pub long_context: Option<LongContext>,
}

/// Long-context tier: applies when a single request's prompt (input +
/// cache reads + cache writes) is strictly over `above` tokens.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct LongContext {
    pub above: u64,
    pub input: f64,
    pub cache_write_5m: f64,
    pub cache_write_1h: f64,
    pub cache_read: f64,
    pub output: f64,
}

impl Rate {
    /// The rate that applies to one request with this prompt size.
    #[must_use]
    pub fn for_prompt(&self, prompt_tokens: u64) -> Rate {
        match self.long_context {
            Some(l) if prompt_tokens > l.above => Rate {
                input: l.input,
                cache_write_5m: l.cache_write_5m,
                cache_write_1h: l.cache_write_1h,
                cache_read: l.cache_read,
                output: l.output,
                long_context: None,
            },
            _ => Rate {
                long_context: None,
                ..*self
            },
        }
    }
}

/// The price table: rates by canonical model key, plus friendly aliases.
#[derive(Debug, Deserialize)]
pub struct Pricing {
    pub models: BTreeMap<String, Rate>,
    #[serde(default)]
    pub aliases: BTreeMap<String, String>,
}

impl Pricing {
    /// The table in `path`, or the embedded default when `None`.
    pub fn load(path: Option<&Path>) -> Result<Self, PricingError> {
        let Some(path) = path else {
            return Ok(toml::from_str(DEFAULT_TOML)?);
        };
        let text = std::fs::read_to_string(path).map_err(|source| PricingError::Read {
            path: path.to_owned(),
            source,
        })?;
        Ok(toml::from_str(&text)?)
    }

    /// The embedded table, parsed once.
    ///
    /// # Panics
    ///
    /// If the embedded `pricing.toml` does not parse, which is a build
    /// defect the tests catch.
    pub fn embedded() -> &'static Pricing {
        &EMBEDDED
    }

    /// Canonical key for a model id as any harness reports it.
    pub fn normalize(model: &str) -> String {
        let mut key = model.trim().to_ascii_lowercase().replace('.', "-");
        // Strip a provider prefix ("github-copilot/claude-opus-5").
        if let Some(idx) = key.rfind('/') {
            key = key[idx + 1..].to_owned();
        }
        // Strip a trailing -YYYYMMDD snapshot suffix. Compared as bytes:
        // the cut point of a non-ASCII id may fall inside a character.
        if key.len() > 9 {
            let cut = key.len() - 9;
            let tail = &key.as_bytes()[cut..];
            if tail[0] == b'-' && tail[1..].iter().all(u8::is_ascii_digit) {
                key.truncate(cut);
            }
        }
        key
    }

    /// Resolve an alias ("opus") or model id to a canonical key that has
    /// a rate. `None` when nothing matches.
    pub fn resolve(&self, name: &str) -> Option<String> {
        let direct = Self::normalize(name);
        if self.models.contains_key(&direct) {
            return Some(direct);
        }
        let via_alias = self.aliases.get(&name.to_ascii_lowercase())?;
        let key = Self::normalize(via_alias);
        self.models.contains_key(&key).then_some(key)
    }

    /// The rate for a model id (not an alias; see [`Pricing::resolve`]).
    pub fn rate(&self, model: &str) -> Option<Rate> {
        self.models.get(&Self::normalize(model)).copied()
    }

    /// USD for a Claude Code usage block under `model`'s rate. `None`
    /// when the model has no rate.
    pub fn usd_claude(&self, model: &str, u: &Usage) -> Option<f64> {
        let r = self.rate(model)?;
        Some(usd_for(&r, u))
    }

    /// Like `usd_claude` but always at the base tier, for aggregated
    /// usage where per-request prompt size is unknown.
    pub fn usd_claude_base(&self, model: &str, u: &Usage) -> Option<f64> {
        let r = self.rate(model)?;
        Some(usd_with(&r.for_prompt(0), u))
    }

    /// USD for opencode-style tokens (no 1h/5m split; writes at 5m), always
    /// at the base tier (aggregated tokens).
    pub fn usd_tokens_base(
        &self,
        model: &str,
        input: u64,
        cache_write: u64,
        cache_read: u64,
        output: u64,
    ) -> Option<f64> {
        let r = self.rate(model)?.for_prompt(0);
        Some(tokens_usd(&r, input, cache_write, cache_read, output))
    }

    /// USD for opencode-style tokens of one request: picks the
    /// long-context tier from the request's own prompt size.
    pub fn usd_tokens(
        &self,
        model: &str,
        input: u64,
        cache_write: u64,
        cache_read: u64,
        output: u64,
    ) -> Option<f64> {
        let r = self
            .rate(model)?
            .for_prompt(input + cache_read + cache_write);
        Some(tokens_usd(&r, input, cache_write, cache_read, output))
    }

    /// [`Pricing::usd_tokens`] for the [`Tokens`] of one request.
    /// `reasoning`, which opencode counts apart from `output`, is not
    /// priced.
    pub fn usd_opencode(&self, model: &str, t: &Tokens) -> Option<f64> {
        self.usd_tokens(model, t.input, t.cache_write, t.cache_read, t.output)
    }
}

/// Short display name of a Claude model id (`claude-opus-4-7-20250514`
/// is `opus 4.7`). Any other id is returned exactly as passed in.
pub fn short_name(model_id: &str) -> String {
    claude_short_name(&Pricing::normalize(model_id)).unwrap_or_else(|| model_id.to_owned())
}

/// `claude-<family>-<major>[-<minor>]` as `family major[.minor]`.
fn claude_short_name(key: &str) -> Option<String> {
    let (family, version) = key.strip_prefix("claude-")?.split_once('-')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if family.is_empty() || !family.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    match version.split_once('-') {
        None if digits(version) => Some(format!("{family} {version}")),
        Some((major, minor)) if digits(major) && digits(minor) => {
            Some(format!("{family} {major}.{minor}"))
        }
        _ => None,
    }
}

#[allow(
    clippy::cast_precision_loss,
    reason = "token counts are far below 2^52"
)]
fn tokens_usd(r: &Rate, input: u64, cache_write: u64, cache_read: u64, output: u64) -> f64 {
    (input as f64 * r.input
        + cache_write as f64 * r.cache_write_5m
        + cache_read as f64 * r.cache_read
        + output as f64 * r.output)
        / 1_000_000.0
}

/// USD for one request's usage; picks the long-context tier from the
/// request's own prompt size.
pub fn usd_for(r: &Rate, u: &Usage) -> f64 {
    let writes = u
        .cache_creation
        .max(u.cache_creation_1h + u.cache_creation_5m);
    usd_with(&r.for_prompt(u.input + u.cache_read + writes), u)
}

#[allow(
    clippy::cast_precision_loss,
    reason = "token counts are far below 2^52"
)]
fn usd_with(r: &Rate, u: &Usage) -> f64 {
    // Claude reports the TTL split when it applies; otherwise price all
    // cache writes at the 5m rate.
    let (w1h, w5m) = if u.cache_creation_1h + u.cache_creation_5m > 0 {
        (u.cache_creation_1h, u.cache_creation_5m)
    } else {
        (0, u.cache_creation)
    };
    (u.input as f64 * r.input
        + w1h as f64 * r.cache_write_1h
        + w5m as f64 * r.cache_write_5m
        + u.cache_read as f64 * r.cache_read
        + u.output as f64 * r.output)
        / 1_000_000.0
}

#[cfg(test)]
mod tests;
