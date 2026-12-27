# skein-git

Pure-Rust libgit2 wrapper for the git work Skein needs. Tauri-free, synchronous, local-only.
Git logic goes here, not in the daemon or app DTO layers, so it is testable.

## Modules

`lib.rs` only re-exports (#19); every public symbol imports from the crate root. `repo` (open,
branches, HEAD), `worktree` (add, restore, list, remove; `propose_worktree_path` gives the
sibling dir `<repo>-wt/<slug>`), `status`, `diff` (workdir diff; `head_blob` is the review
baseline's source, #211), `range` (commit ranges for the review surface, #212), `error`.

## Rules

- Skein performs no git mutations on the user's work: no commit, merge, push or pull request
  (D9 on #52, corrected; #182 closed not planned). The only writes here are worktree add,
  restore and remove.
- A tested git-CLI write layer sits unshipped in `2bcae5a` (tag `archive/214-land-actions`).
  If an issue ever needs writes, lift it, do not rewrite it.
- git2 is built without the `https`/`ssh` features (workspace `Cargo.toml`), so no network remote
  can be reached.
- Tests in `tests/` use tempfile repos built with `git2`. Never spawn a bare `git` in a test.
- `add_worktree` rolls back the branch, admin entry and folder it made when the add
  fails (#449): callers remove nothing from disk themselves.
