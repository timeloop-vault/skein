# skein-review

The review model (#211 D3/D4, #212 D6). Tauri-free and pure: no repo, no database.

## Modules

`content` (what is on disk: text, binary, too large, symlink, unreadable), `hunks` (diff
baseline to worktree, accept, reject), `anchor` (where a comment lives now), `image`.

## Rules

- Accept and reject are asymmetric (#211). Accept advances the baseline and never writes to
  disk. Reject writes the worktree back and never moves the baseline.
- Both are byte-exact: they splice line slices that keep their terminators and rebuild nothing
  from the rendered hunk, so CRLF, mixed endings and a missing final newline survive.
- Hunks have no persistent id. The caller echoes the hunk it rendered; the diff is recomputed
  and must match exactly, else `ReviewError::Stale`.
- Comments anchor on the TEXT they were written against, never on a line number: exact, exact
  elsewhere, maximum overlap (at least `MIN_CONFIDENCE`), then outdated. Never silently move or
  drop a comment (#212). The matcher's tests are table tests with no repo.
