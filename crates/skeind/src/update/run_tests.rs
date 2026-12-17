use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Router;
use axum::routing::get;

use super::*;
use crate::update::unpack::tests::package_of;
use crate::update::verify::tests::{keypair, pub_b64, sign};
use crate::update::wait::is_target;

const LABEL: &str = "linux-x86_64";

fn name_of(version: &str) -> String {
    format!("skeind-{version}-{LABEL}.tar.gz")
}

fn comment(file: &str, version: &str) -> String {
    format!("timestamp:1700000000\tfile:{file}\tversion:{version}")
}

/// A release server; `hits` counts archive downloads.
struct Release {
    base: String,
    hits: Arc<AtomicUsize>,
}

/// Serves `latest` and, at `/download/v<version>/<name>`, the given archive
/// and signature.
async fn serve(latest: &str, version: &str, archive: Vec<u8>, sig: Vec<u8>) -> Release {
    let hits = Arc::new(AtomicUsize::new(0));
    let counted = hits.clone();
    let url = format!("/download/v{version}/{}", name_of(version));
    let manifest = format!(r#"{{"version":"{latest}"}}"#);
    let app = Router::new()
        .route(
            "/latest/download/latest.json",
            get(move || async move { manifest }),
        )
        .route(
            &url,
            get(move || async move {
                counted.fetch_add(1, Ordering::SeqCst);
                archive
            }),
        )
        .route(&format!("{url}.sig"), get(move || async move { sig }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    Release {
        base: format!("http://{addr}"),
        hits,
    }
}

fn put(dir: &Path, rel: &str, body: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, body).unwrap();
}

fn old_install() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    put(d.path(), "skeind", "old-bin");
    put(d.path(), "harness-config/old.json", "old");
    put(d.path(), "units/old.service", "old");
    d
}

/// Every file under `dir` by relative path.
fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(root, &p, out);
            } else {
                let rel = p.strip_prefix(root).unwrap().to_string_lossy().into_owned();
                out.insert(rel, std::fs::read(&p).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

fn inputs<'a>(
    dir: &'a Path,
    base: &'a str,
    key: &'a str,
    own: &'a str,
    requested: Option<&'a str>,
) -> Inputs<'a> {
    Inputs {
        install_dir: dir,
        base,
        pubkey: key,
        own_version: own,
        label: LABEL,
        requested,
    }
}

#[allow(clippy::unnecessary_wraps)]
fn ok(_: &Path, _: &Version) -> Result<(), String> {
    Ok(())
}

fn signed_release_args(version: &str, kp: &minisign::KeyPair) -> (Vec<u8>, Vec<u8>) {
    let name = name_of(version);
    let archive = package_of(name.strip_suffix(".tar.gz").unwrap(), b"new-bin");
    let sig = sign(kp, &archive, &comment(&name, version));
    (archive, sig)
}

fn no_staging(dir: &Path) {
    assert!(!dir.join(".update-staging").exists());
}

#[tokio::test]
async fn a_host_one_version_behind_is_updated() {
    let kp = keypair();
    let (archive, sig) = signed_release_args("1.1.0", &kp);
    let rel = serve("v1.1.0", "1.1.0", archive, sig).await;
    let dir = old_install();
    let key = pub_b64(&kp);
    let out = apply(&inputs(dir.path(), &rel.base, &key, "1.0.0", None), &ok)
        .await
        .unwrap();
    assert_eq!(out, Outcome::Installed(Version::new(1, 1, 0)));
    assert_eq!(
        std::fs::read(dir.path().join("skeind")).unwrap(),
        b"new-bin"
    );
    assert!(dir.path().join("harness-config/new.json").is_file());
    assert!(!dir.path().join("harness-config/old.json").exists());
    no_staging(dir.path());
}

async fn refused_leaves_install(rel: &Release, key: &str) {
    let dir = old_install();
    let before = snapshot(dir.path());
    let r = apply(&inputs(dir.path(), &rel.base, key, "1.0.0", None), &ok).await;
    assert!(r.is_err(), "{r:?}");
    assert_eq!(snapshot(dir.path()), before);
    no_staging(dir.path());
}

#[tokio::test]
async fn a_signature_by_another_key_is_refused() {
    let (ours, theirs) = (keypair(), keypair());
    let (archive, sig) = signed_release_args("1.1.0", &theirs);
    let rel = serve("1.1.0", "1.1.0", archive, sig).await;
    refused_leaves_install(&rel, &pub_b64(&ours)).await;
}

#[tokio::test]
async fn a_tampered_archive_is_refused() {
    let kp = keypair();
    let (mut archive, sig) = signed_release_args("1.1.0", &kp);
    archive[20] ^= 1;
    let rel = serve("1.1.0", "1.1.0", archive, sig).await;
    refused_leaves_install(&rel, &pub_b64(&kp)).await;
}

#[tokio::test]
async fn a_signature_for_another_versions_file_is_refused() {
    let kp = keypair();
    let archive = package_of("skeind-1.1.0-linux-x86_64", b"new-bin");
    let sig = sign(&kp, &archive, &comment(&name_of("1.0.9"), "1.0.9"));
    let rel = serve("1.1.0", "1.1.0", archive, sig).await;
    refused_leaves_install(&rel, &pub_b64(&kp)).await;
}

#[tokio::test]
async fn an_older_latest_needs_an_explicit_version() {
    let kp = keypair();
    let (archive, sig) = signed_release_args("1.1.0", &kp);
    let rel = serve("1.1.0", "1.1.0", archive, sig).await;
    let key = pub_b64(&kp);
    let dir = old_install();
    let err = apply(&inputs(dir.path(), &rel.base, &key, "2.0.0", None), &ok)
        .await
        .unwrap_err();
    assert!(
        err.contains("older") && err.contains("--version 1.1.0"),
        "{err}"
    );
    assert_eq!(rel.hits.load(Ordering::SeqCst), 0);
    let out = apply(
        &inputs(dir.path(), &rel.base, &key, "2.0.0", Some("v1.1.0")),
        &ok,
    )
    .await
    .unwrap();
    assert_eq!(out, Outcome::Installed(Version::new(1, 1, 0)));
    assert_eq!(
        std::fs::read(dir.path().join("skeind")).unwrap(),
        b"new-bin"
    );
}

#[tokio::test]
async fn the_same_version_downloads_nothing() {
    let kp = keypair();
    let (archive, sig) = signed_release_args("1.1.0", &kp);
    let rel = serve("1.1.0", "1.1.0", archive, sig).await;
    let dir = old_install();
    let before = snapshot(dir.path());
    let out = apply(
        &inputs(dir.path(), &rel.base, &pub_b64(&kp), "1.1.0+abc1234", None),
        &ok,
    )
    .await
    .unwrap();
    assert_eq!(out, Outcome::UpToDate);
    assert_eq!(rel.hits.load(Ordering::SeqCst), 0);
    assert_eq!(snapshot(dir.path()), before);
}

#[tokio::test]
async fn a_failing_run_check_changes_nothing() {
    let kp = keypair();
    let (archive, sig) = signed_release_args("1.1.0", &kp);
    let rel = serve("1.1.0", "1.1.0", archive, sig).await;
    let dir = old_install();
    let before = snapshot(dir.path());
    let fail = |_: &Path, _: &Version| Err(messages_does_not_run());
    let err = apply(
        &inputs(dir.path(), &rel.base, &pub_b64(&kp), "1.0.0", None),
        &fail,
    )
    .await
    .unwrap_err();
    assert!(err.contains("nothing was changed"), "{err}");
    assert_eq!(snapshot(dir.path()), before);
    no_staging(dir.path());
}

fn messages_does_not_run() -> String {
    msg::DOES_NOT_RUN.to_owned()
}

#[test]
fn the_daemon_build_is_matched_without_its_metadata() {
    let t = Version::new(1, 1, 0);
    assert!(is_target("1.1.0", &t));
    assert!(is_target("1.1.0+abc", &t));
    assert!(!is_target("1.0.0", &t));
    assert!(!is_target("dev", &t));
}
