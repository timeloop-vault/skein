use axum::Router;
use axum::http::StatusCode;
use axum::response::Redirect;
use axum::routing::get;

use super::*;

async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{addr}")
}

fn v() -> semver::Version {
    semver::Version::new(1, 2, 3)
}

const SIG: &str = "/download/v1.2.3/pkg.tar.gz.sig";
const ARC: &str = "/download/v1.2.3/pkg.tar.gz";

fn package_app(sig: &'static [u8], archive: &'static [u8]) -> Router {
    Router::new()
        .route(SIG, get(move || async move { sig }))
        .route(ARC, get(move || async move { archive }))
}

#[tokio::test]
async fn latest_version_reads_the_manifest() {
    let app = Router::new().route(
        "/latest/download/latest.json",
        get(|| async { r#"{"version":"0.5.12","notes":"x"}"# }),
    );
    let f = Fetcher::new(&serve(app).await).unwrap();
    assert_eq!(f.latest_version().await.unwrap(), "0.5.12");
}

#[tokio::test]
async fn bad_manifests_are_errors() {
    for body in [r#"{"name":"x"}"#, "not json", r#"{"version":5}"#] {
        let app = Router::new().route(
            "/latest/download/latest.json",
            get(move || async move { body }),
        );
        let f = Fetcher::new(&serve(app).await).unwrap();
        assert!(f.latest_version().await.is_err(), "{body}");
    }
}

#[tokio::test]
async fn package_returns_the_served_bytes() {
    let f = Fetcher::new(&serve(package_app(b"sigbytes", b"\x00archive\xff")).await).unwrap();
    let p = f.package(&v(), "pkg.tar.gz").await.unwrap();
    assert_eq!(p.signature, b"sigbytes");
    assert_eq!(p.archive, b"\x00archive\xff");
}

#[tokio::test]
async fn missing_archive_names_the_package() {
    let app = Router::new().route(SIG, get(|| async { "s" }));
    let f = Fetcher::new(&serve(app).await).unwrap();
    let err = f.package(&v(), "pkg.tar.gz").await.err().unwrap();
    assert_eq!(err, "release 1.2.3 has no host package pkg.tar.gz");
}

#[tokio::test]
async fn server_error_carries_the_code() {
    let app = Router::new().route(SIG, get(|| async { StatusCode::INTERNAL_SERVER_ERROR }));
    let f = Fetcher::new(&serve(app).await).unwrap();
    let err = f.package(&v(), "pkg.tar.gz").await.err().unwrap();
    assert!(err.contains("500") && err.contains(SIG), "{err}");
}

#[tokio::test]
async fn oversized_bodies_are_refused() {
    let mut f = Fetcher::new(&serve(package_app(b"sig", b"0123456789")).await).unwrap();
    f.archive_cap = 9;
    let err = f.package(&v(), "pkg.tar.gz").await.err().unwrap();
    assert!(err.contains("larger than"), "{err}");
    f.archive_cap = 10;
    assert!(f.package(&v(), "pkg.tar.gz").await.is_ok());
    f.signature_cap = 2;
    assert!(f.package(&v(), "pkg.tar.gz").await.is_err());
}

#[tokio::test]
async fn a_body_without_content_length_is_cut_off() {
    let app = Router::new().route(
        "/latest/download/latest.json",
        get(|| async {
            let chunks = futures_util::stream::iter(
                (0..200).map(|_| Ok::<_, std::io::Error>(vec![b'x'; 10])),
            );
            axum::body::Body::from_stream(chunks)
        }),
    );
    let mut f = Fetcher::new(&serve(app).await).unwrap();
    f.manifest_cap = 100;
    let err = f.latest_version().await.unwrap_err();
    assert!(err.contains("larger than"), "{err}");
}

#[tokio::test]
async fn redirects_are_followed() {
    let app = package_app(b"s", b"a").route(
        "/download/v1.2.3/moved.tar.gz",
        get(|| async { Redirect::temporary(ARC) }),
    );
    let f = Fetcher::new(&serve(app).await).unwrap();
    let body = f
        .get(&format!("{}/download/v1.2.3/moved.tar.gz", f.base), 10)
        .await;
    assert_eq!(body.unwrap().unwrap(), b"a");
}

#[tokio::test]
async fn a_redirect_to_plain_http_elsewhere_is_refused() {
    let app = Router::new().route(
        "/to-http",
        get(|| async { Redirect::temporary("http://example.com/x") }),
    );
    let f = Fetcher::new(&serve(app).await).unwrap();
    let err = f.get(&format!("{}/to-http", f.base), 10).await.unwrap_err();
    assert!(err.contains("cannot reach"), "{err}");
}

#[tokio::test]
async fn a_redirect_to_loopback_http_is_followed() {
    let app =
        package_app(b"s", b"a").route("/to-loopback", get(|| async { Redirect::temporary(ARC) }));
    let base = serve(app).await;
    let f = Fetcher::new(&base).unwrap();
    let body = f.get(&format!("{base}/to-loopback"), 10).await;
    assert_eq!(body.unwrap().unwrap(), b"a");
}

#[test]
fn loopback_hosts_are_told_apart() {
    for (u, want) in [
        ("http://127.0.0.1:1/x", true),
        ("http://localhost/x", true),
        ("http://[::1]:2/x", true),
        ("http://example.com/x", false),
        ("http://127.0.0.1.example.com/x", false),
    ] {
        assert_eq!(is_loopback(&reqwest::Url::parse(u).unwrap()), want, "{u}");
    }
}

#[test]
fn check_base_table() {
    for ok in [
        DEFAULT_BASE,
        "https://example.com/x",
        "http://127.0.0.1:8080",
        "http://localhost",
        "http://[::1]:9",
    ] {
        assert!(check_base(ok).is_ok(), "{ok}");
    }
    for bad in [
        "http://example.com",
        "ftp://127.0.0.1",
        "not a url",
        "",
        "file:///tmp",
    ] {
        assert!(check_base(bad).is_err(), "{bad}");
    }
}
