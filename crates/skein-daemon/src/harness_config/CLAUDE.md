# harness_config

What Skein injects at spawn so an agent CLI finds the agent API (#215), and the Claude status line
wrapper (#900). The logic is `../harness_config.rs`; `statusline.rs` is here.

## Injection

- Session-scoped and **additive**: Claude Code gets `--plugin-dir
  <resources>/harness-config/claude-plugin`, opencode gets `OPENCODE_CONFIG`. The user's plugins
  and config still load, and a repo's `opencode.json` beats Skein's.
- **Nothing is written into the worktree** (it would show in the review's own diff, raise an MCP
  trust prompt and point at a dead port later). Hermes is the exception: an entry in Skein's own
  profile file (#626, see `docs/agent-api.md`, "Hermes").
- No bound agent API = no injection, or the config would expand an unset variable.
- Gate on the harness **kind and the program** (`program_is`): after "press Enter for shell" the
  record still says `claude` but the argv is a shell, and `--plugin-dir` would break the spawn.
- The post-exit shell gets the environment form instead: `CLAUDE_CODE_PLUGIN_DIRS` (#318) or
  `OPENCODE_CONFIG` (#517).
- A v2 opencode spawn gets `opencode.v2.json`: v2-native `mcp.servers` plus `codemode: false`,
  else v2 hides MCP tools behind its `execute` tool (#695). v1 rejects v2's keys.
- `OPENCODE_CONFIG` is reserved only **while** being injected; switching injection off in Settings
  gives the key back to the user.
- The bundle paths here must agree with `tauri.conf.json` `resources`. The bundle is in
  `app/src-tauri/harness-config/`.

## Plan usage (#900)

- Source: the `rate_limits` Claude Code passes to its status line, **nothing else** (no usage
  endpoint, no credentials). Flow and limits: `docs/plan-usage.md`.
- A plugin cannot define `statusLine`, so the wrapper goes in the one `--settings` JSON (shared with
  the wheel setting). That layer replaces the user's whole `statusLine`, so the user's command is
  resolved at spawn and passed in `SKEIN_USER_STATUSLINE`.
- `claude_settings_args` is kept out of `Injection`: a non-empty injection is reported as "review
  tools injected".
- The daemon keeps only the latest report, in memory (`../plan_usage.rs`).
