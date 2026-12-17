//! Downloads for `skeind update` (#994): the newest version from the release
//! manifest, and a host package with its signature. Nothing touches disk and
//! nothing downloaded is parsed beyond the manifest JSON.

use std::time::Duration;

use reqwest::{Client, Response, StatusCode, redirect::Policy};

/// Where releases live; `latest/download/latest.json` and
/// `download/v<version>/<file>` hang off it.
pub const DEFAULT_BASE: &str = "https://github.com/timeloop-vault/skein/releases";

const MANIFEST_CAP: u64 = 1 << 20;
const SIGNATURE_CAP: u64 = 16 << 10;
const ARCHIVE_CAP: u64 = 256 << 20;

/// A downloaded host package, not yet verified.
pub struct Package {
    pub archive: Vec<u8>,
    pub signature: Vec<u8>,
}

/// Refuses a base that is not `https`, except `http` on loopback (tests and a
/// local mirror).
pub fn check_base(base: &str) -> Result<(), String> {
    let rule = "the update base must be an https URL (http only on 127.0.0.1, localhost or [::1])";
    let url =
        reqwest::Url::parse(base).map_err(|e| format!("bad update base {base:?}: {e}; {rule}"))?;
    match url.scheme() {
        "https" => Ok(()),
        "http" if is_loopback(&url) => Ok(()),
        _ => Err(format!("refusing update base {base:?}: {rule}")),
    }
}

fn is_loopback(url: &reqwest::Url) -> bool {
    matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
}

/// Follows up to 10 redirects, and refuses a hop to plain `http` unless it
/// goes to a loopback host.
pub fn redirect_policy() -> Policy {
    Policy::custom(|attempt| {
        if attempt.previous().len() >= 10 {
            attempt.error("too many redirects")
        } else if attempt.url().scheme() == "http" && !is_loopback(attempt.url()) {
            attempt.error("refusing a redirect to plain http")
        } else {
            attempt.follow()
        }
    })
}

/// One HTTP client plus the release base it talks to.
pub struct Fetcher {
    client: Client,
    base: String,
    manifest_cap: u64,
    signature_cap: u64,
    archive_cap: u64,
}

impl Fetcher {
    pub fn new(base: &str) -> Result<Self, String> {
        check_base(base)?;
        // reqwest builds its TLS config from the process default provider.
        skein_daemon::tls::install_rustls_provider();
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(30))
            .timeout(Duration::from_secs(600))
            .redirect(redirect_policy())
            .user_agent(format!("skeind/{}", crate::build::VERSION))
            .build()
            .map_err(|e| format!("cannot build the HTTP client: {e}"))?;
        Ok(Self {
            client,
            base: base.trim_end_matches('/').to_owned(),
            manifest_cap: MANIFEST_CAP,
            signature_cap: SIGNATURE_CAP,
            archive_cap: ARCHIVE_CAP,
        })
    }

    /// The `version` of the newest release's manifest.
    pub async fn latest_version(&self) -> Result<String, String> {
        let url = format!("{}/latest/download/latest.json", self.base);
        let body = self.get(&url, self.manifest_cap).await?.map_err(|status| {
            format!(
                "cannot read the release manifest at {url}: HTTP {}",
                status.as_u16()
            )
        })?;
        let json: serde_json::Value = serde_json::from_slice(&body)
            .map_err(|e| format!("the release manifest at {url} is not JSON: {e}"))?;
        json.get("version")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| format!("the release manifest at {url} has no version"))
    }

    /// The signature, then the archive, of a release's host package.
    pub async fn package(
        &self,
        version: &semver::Version,
        archive_name: &str,
    ) -> Result<Package, String> {
        let url = format!("{}/download/v{version}/{archive_name}", self.base);
        let sig_url = format!("{url}.sig");
        let signature = self
            .file(&sig_url, self.signature_cap, version, archive_name)
            .await?;
        let archive = self
            .file(&url, self.archive_cap, version, archive_name)
            .await?;
        Ok(Package { archive, signature })
    }

    async fn file(
        &self,
        url: &str,
        cap: u64,
        version: &semver::Version,
        name: &str,
    ) -> Result<Vec<u8>, String> {
        self.get(url, cap).await?.map_err(|status| {
            if status == StatusCode::NOT_FOUND {
                format!("release {version} has no host package {name}")
            } else {
                format!("download of {url} failed: HTTP {}", status.as_u16())
            }
        })
    }

    /// The body of a GET, or the non-success status. Outer error: transport
    /// failure or a body over `cap`.
    async fn get(&self, url: &str, cap: u64) -> Result<Result<Vec<u8>, StatusCode>, String> {
        let mut resp = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|e| format!("cannot reach {url}: {e}"))?;
        if !resp.status().is_success() {
            return Ok(Err(resp.status()));
        }
        read_capped(&mut resp, url, cap).await.map(Ok)
    }
}

/// Reads a body, stopping with an error once it passes `cap`.
async fn read_capped(resp: &mut Response, url: &str, cap: u64) -> Result<Vec<u8>, String> {
    let too_big = || format!("{url} is larger than the {cap} byte limit");
    if resp.content_length().is_some_and(|n| n > cap) {
        return Err(too_big());
    }
    let mut body = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("download of {url} failed: {e}"))?
    {
        if body.len() as u64 + chunk.len() as u64 > cap {
            return Err(too_big());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[cfg(test)]
#[path = "fetch_tests.rs"]
mod tests;
