//! `skein_usd_claude(model, input, cache_creation, cache_read, output,
//! cache_creation_1h, cache_creation_5m)`: the list price of one API response,
//! NULL when the model has no rate. A function, so pricing stays per request
//! (the long-context tier depends on each prompt's size) while the sums stay
//! in SQL.

use rusqlite::Connection;
use rusqlite::functions::{Context, FunctionFlags};
use skein_harness::claude::Usage;
use skein_harness::pricing::Pricing;

use super::err;

pub(super) fn register(conn: &Connection) -> Result<(), String> {
    conn.create_scalar_function(
        "skein_usd_claude",
        7,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        usd,
    )
    .map_err(err)
}

fn usd(ctx: &Context<'_>) -> rusqlite::Result<Option<f64>> {
    let Ok(model) = ctx.get_raw(0).as_str() else {
        return Ok(None);
    };
    let tokens =
        |i| -> rusqlite::Result<u64> { Ok(u64::try_from(ctx.get::<i64>(i)?).unwrap_or(0)) };
    let usage = Usage {
        input: tokens(1)?,
        cache_creation: tokens(2)?,
        cache_read: tokens(3)?,
        output: tokens(4)?,
        cache_creation_1h: tokens(5)?,
        cache_creation_5m: tokens(6)?,
        ..Usage::default()
    };
    Ok(Pricing::embedded().usd_claude(model, &usage))
}
