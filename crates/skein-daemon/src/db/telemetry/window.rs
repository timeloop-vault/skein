//! A [`TelemetryWindow`] as epoch ms, using `SQLite`'s date functions.

use rusqlite::{Connection, params};
use skein_proto::telemetry::TelemetryWindow;

use super::err;

/// The time zone calendar days are cut in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    /// The host's local time.
    Local,
    /// A fixed offset from UTC, for tests.
    Fixed { minutes: i32 },
}

impl Zone {
    /// The `SQLite` modifier that turns UTC into this zone's time.
    pub(super) fn to_zone(self) -> String {
        match self {
            Self::Local => "localtime".to_owned(),
            Self::Fixed { minutes } => offset(minutes),
        }
    }

    /// The modifier that turns this zone's time back into UTC.
    fn to_utc(self) -> String {
        match self {
            Self::Local => "utc".to_owned(),
            Self::Fixed { minutes } => offset(-minutes),
        }
    }
}

fn offset(minutes: i32) -> String {
    let sign = if minutes < 0 { '-' } else { '+' };
    let m = minutes.unsigned_abs();
    format!("{sign}{:02}:{:02}", m / 60, m % 60)
}

/// `since <= t < until`, epoch ms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Bounds {
    pub since: i64,
    pub until: i64,
}

const INVALID: &str = "invalid_window";

/// The bounds of `window`; `None` for `all`.
pub(super) fn resolve(
    conn: &Connection,
    window: &TelemetryWindow,
    now_ms: i64,
    zone: Zone,
) -> Result<Option<Bounds>, String> {
    // Local midnight of today shifted by whole calendar days, so a day of 23
    // or 25 hours stays one day.
    let day = |shift: &str| -> Result<i64, String> {
        let date: String = conn
            .query_row(
                "SELECT date(?1, 'unixepoch', ?2, 'start of day', ?3)",
                params![now_ms.div_euclid(1000), zone.to_zone(), shift],
                |r| r.get(0),
            )
            .map_err(err)?;
        midnight(conn, &date, "+0 day", zone)
    };
    let last = |shift: &str| -> Result<Option<Bounds>, String> {
        Ok(Some(Bounds {
            since: day(shift)?,
            until: day("+1 day")?,
        }))
    };
    match window {
        TelemetryWindow::All => Ok(None),
        TelemetryWindow::Today => last("+0 day"),
        TelemetryWindow::Last7Days => last("-6 days"),
        TelemetryWindow::Last30Days => last("-29 days"),
        TelemetryWindow::Month { month } => {
            if !is_month(month) {
                return Err(INVALID.to_owned());
            }
            let first = |shift: &str| midnight(conn, &format!("{month}-01"), shift, zone);
            Ok(Some(Bounds {
                since: first("+0 month")?,
                until: first("+1 month")?,
            }))
        }
        TelemetryWindow::Range { from_ms, to_ms } => {
            if to_ms <= from_ms {
                return Err(INVALID.to_owned());
            }
            Ok(Some(Bounds {
                since: *from_ms,
                until: *to_ms,
            }))
        }
    }
}

const HOUR_MS: i64 = 3_600_000;

/// The first instant of the local day `date` (`YYYY-MM-DD`) moved by `shift`;
/// `invalid_window` past `SQLite`'s last date.
pub(super) fn midnight(
    conn: &Connection,
    date: &str,
    shift: &str,
    zone: Zone,
) -> Result<i64, String> {
    let sql = "SELECT d, t * 1000, date(t, 'unixepoch', ?4), date(t - 3600, 'unixepoch', ?4) \
        FROM (SELECT d, unixepoch(d, ?3) AS t FROM (SELECT date(?1, ?2) AS d))";
    let params = params![date, shift, zone.to_utc(), zone.to_zone()];
    conn.query_row(sql, params, |r| {
        let Some(edge) = r.get::<_, Option<i64>>(1)? else {
            return Ok(None);
        };
        let day: String = r.get(0)?;
        let at_edge: String = r.get(2)?;
        let before: String = r.get(3)?;
        Ok(Some(first_instant(edge, &day, &at_edge, &before)))
    })
    .map_err(err)?
    .ok_or_else(|| INVALID.to_owned())
}

/// Corrects `edge`, `SQLite`'s idea of local midnight of `day`, where a DST
/// change at midnight throws it off: `at_edge` and `hour_before` are the local
/// dates at `edge` and an hour earlier. A skipped midnight lands on the day
/// before; a repeated one may land on its second pass.
pub(super) fn first_instant(edge: i64, day: &str, at_edge: &str, hour_before: &str) -> i64 {
    if at_edge < day {
        edge + HOUR_MS
    } else if hour_before == day {
        edge - HOUR_MS
    } else {
        edge
    }
}

/// Strictly `YYYY-MM` with a month of 01 to 12.
fn is_month(s: &str) -> bool {
    let digits = |part: &str, len| part.len() == len && part.bytes().all(|b| b.is_ascii_digit());
    s.split_once('-')
        .is_some_and(|(y, m)| digits(y, 4) && digits(m, 2) && matches!(m.parse::<u8>(), Ok(1..=12)))
}
