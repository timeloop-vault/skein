//! Command-line parsing, by hand and pure so it can be unit-tested.
//!
//! Every value is required and none has a default: the helper must never
//! guess which profile's daemon it belongs to.

use std::ffi::OsString;
use std::path::PathBuf;

/// The six required settings.
#[derive(Debug, PartialEq, Eq)]
pub struct Args {
    /// The bundle identifier of the profile; names the daemon's endpoint.
    pub identifier: String,
    /// Where the daemon's state lives.
    pub data_dir: PathBuf,
    /// Where this helper writes its log.
    pub log_dir: PathBuf,
    /// The profile's deep-link scheme (`skein`, `skein-local`, `skein-dev`).
    pub scheme: String,
    /// The display name ("Skein", "Skein (local)", "Skein (dev)").
    pub label: String,
    /// The main executable of the app that started the tray (absolute):
    /// "Open Skein" launches exactly this, never the OS's pick (#918).
    pub app_exe: PathBuf,
}

/// Whether `s` is a URL scheme: an ASCII letter, then letters, digits,
/// `+`, `-` or `.`.
fn is_scheme(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// Parses the arguments after the program name. The path values are taken
/// as OS strings, so a non-UTF-8 path survives; the text values must be UTF-8.
///
/// # Errors
/// A message naming the unknown, repeated, valueless, missing or invalid
/// argument.
pub fn parse<I: IntoIterator<Item = OsString>>(args: I) -> Result<Args, String> {
    let mut identifier = None;
    let mut data_dir = None;
    let mut log_dir = None;
    let mut scheme = None;
    let mut label = None;
    let mut app_exe = None;
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        let flag = arg.to_str().unwrap_or_default();
        let slot = match flag {
            "--identifier" => &mut identifier,
            "--data-dir" => &mut data_dir,
            "--log-dir" => &mut log_dir,
            "--scheme" => &mut scheme,
            "--label" => &mut label,
            "--app-exe" => &mut app_exe,
            _ => return Err(format!("unknown argument `{}`", arg.to_string_lossy())),
        };
        let value = it
            .next()
            .filter(|v| !v.is_empty())
            .ok_or_else(|| format!("`{flag}` needs a value"))?;
        if slot.replace(value).is_some() {
            return Err(format!("`{flag}` given twice"));
        }
    }
    let need = |v: Option<OsString>, name: &str| v.ok_or_else(|| format!("missing {name}"));
    let text = |v: OsString, name: &str| {
        v.into_string()
            .map_err(|_| format!("`{name}` is not valid UTF-8"))
    };
    let scheme = text(need(scheme, "--scheme")?, "--scheme")?;
    if !is_scheme(&scheme) {
        return Err(format!("`--scheme` is not a URL scheme: `{scheme}`"));
    }
    let app_exe = PathBuf::from(need(app_exe, "--app-exe")?);
    if !app_exe.is_absolute() {
        return Err(format!(
            "`--app-exe` is not an absolute path: `{}`",
            app_exe.display()
        ));
    }
    Ok(Args {
        identifier: text(need(identifier, "--identifier")?, "--identifier")?,
        data_dir: need(data_dir, "--data-dir")?.into(),
        log_dir: need(log_dir, "--log-dir")?.into(),
        scheme,
        label: text(need(label, "--label")?, "--label")?,
        app_exe,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: [(&str, &str); 6] = [
        ("--identifier", "x.y"),
        ("--data-dir", "d"),
        ("--log-dir", "l"),
        ("--scheme", "skein-local"),
        ("--label", "Skein (local)"),
        ("--app-exe", ABS),
    ];

    /// Absolute on both Unix and Windows (a drive-less `/x` is relative there).
    #[cfg(windows)]
    const ABS: &str = "C:\\app\\skein-app.exe";
    #[cfg(not(windows))]
    const ABS: &str = "/app/skein-app";

    fn p(a: &[&str]) -> Result<Args, String> {
        parse(a.iter().map(OsString::from))
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_paths_round_trip() {
        use std::os::unix::ffi::{OsStrExt, OsStringExt};
        let os = |b: &[u8]| std::ffi::OsStr::from_bytes(b).to_os_string();
        let (d, l, e) = (&b"/d\xff"[..], &b"/l\xfe"[..], &b"/app/sk\xffein"[..]);
        let a = parse([
            os(b"--identifier"),
            os(b"x.y"),
            os(b"--data-dir"),
            os(d),
            os(b"--log-dir"),
            os(l),
            os(b"--scheme"),
            os(b"skein"),
            os(b"--label"),
            os(b"Skein"),
            os(b"--app-exe"),
            os(e),
        ])
        .unwrap();
        assert_eq!(a.data_dir.into_os_string().into_vec(), d);
        assert_eq!(a.log_dir.into_os_string().into_vec(), l);
        assert_eq!(a.app_exe.into_os_string().into_vec(), e);
    }

    #[cfg(unix)]
    #[test]
    fn a_non_utf8_label_is_an_error() {
        use std::os::unix::ffi::OsStrExt;
        let mut a: Vec<OsString> = without("--label").into_iter().map(Into::into).collect();
        a.extend([
            "--label".into(),
            std::ffi::OsStr::from_bytes(b"Sk\xffein").to_os_string(),
        ]);
        assert!(parse(a).unwrap_err().contains("`--label`"));
    }

    #[cfg(windows)]
    #[test]
    fn an_unpaired_surrogate_path_round_trips() {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        let wide = [0x43, 0x3A, 0x5C, 0xD800];
        let mut a: Vec<OsString> = without("--data-dir").into_iter().map(Into::into).collect();
        a.extend(["--data-dir".into(), OsString::from_wide(&wide)]);
        let got = parse(a).unwrap().data_dir;
        assert_eq!(got.as_os_str().encode_wide().collect::<Vec<_>>(), wide);
    }

    fn without(skip: &str) -> Vec<&'static str> {
        FULL.iter()
            .filter(|(k, _)| *k != skip)
            .flat_map(|(k, v)| [*k, *v])
            .collect()
    }

    #[test]
    fn full_set_parses() {
        let all: Vec<&str> = FULL.iter().flat_map(|(k, v)| [*k, *v]).collect();
        assert_eq!(
            p(&all).unwrap(),
            Args {
                identifier: "x.y".into(),
                data_dir: "d".into(),
                log_dir: "l".into(),
                scheme: "skein-local".into(),
                label: "Skein (local)".into(),
                app_exe: ABS.into(),
            }
        );
    }

    #[test]
    fn the_app_exe_must_be_an_absolute_path() {
        for bad in ["skein-app", "./skein-app", "target/debug/skein-app"] {
            let mut a = without("--app-exe");
            a.extend(["--app-exe", bad]);
            assert!(p(&a).unwrap_err().contains("not an absolute path"), "{bad}");
        }
    }

    #[test]
    fn each_missing_flag_is_named() {
        for (flag, _) in FULL {
            let err = p(&without(flag)).unwrap_err();
            assert_eq!(err, format!("missing {flag}"));
        }
    }

    #[test]
    fn bad_input_is_an_error() {
        assert!(p(&[]).is_err());
        assert!(p(&["--nope"]).unwrap_err().contains("unknown argument"));
        assert!(p(&["--identifier"]).unwrap_err().contains("needs a value"));
        assert!(p(&["--label", ""]).is_err());
        assert!(p(&["--app-exe", ""]).unwrap_err().contains("needs a value"));
        assert!(
            p(&["--identifier", "a", "--identifier", "b"])
                .unwrap_err()
                .contains("twice")
        );
    }

    #[test]
    fn the_scheme_must_be_a_url_scheme() {
        for bad in ["1skein", "-skein", "sk ein", "skein_dev", "skein://", "é"] {
            let mut a = without("--scheme");
            a.extend(["--scheme", bad]);
            assert!(p(&a).unwrap_err().contains("not a URL scheme"), "{bad}");
        }
        for good in ["skein", "skein-dev", "a+b.c-1", "S"] {
            let mut a = without("--scheme");
            a.extend(["--scheme", good]);
            assert_eq!(p(&a).unwrap().scheme, good);
        }
    }
}
