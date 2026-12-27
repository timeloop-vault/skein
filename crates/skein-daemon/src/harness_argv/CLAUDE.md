# harness_argv

The argv of every harness, fresh and resumed (#730). The daemon decides, not the webview. Pure.

## Rules

- Build from the harness **record**, never by matching the shape of the previous argv (that was
  #153 and #170: a new spawn flag silently stopped matching).
- **`Harness.agent` is the authority, not the argv** (#246, #247). Both CLIs bind `--agent` at
  launch, and every builder, resume included, must pass it again (`with_agent`): `claude --resume`
  with no flag restores whatever agent the conversation started as. A new arm needs it too.
- Only a fresh `claude --agent X` fails loudly on a vanished name; resume and both opencode paths
  fall back silently. So the name is checked against the CLI's listing (`agent_check.rs`). Only
  `Unknown` blocks; a degraded listing is `Unverified` and never blocks (it cannot prove a name is
  gone).
- An agent whose `tools` allowlist omits MCP cannot see the review tools at all: healthy
  connection, no error, nothing logged (#215). The UI badges those.

## Deriving argv at spawn (#752)

- The argv of Claude, opencode and Hermes comes from the record at every spawn (`spawn.rs`), not
  from `cmd`. Plain shell and gh-copilot spawn the stored `cmd`; `remote` is built from
  `Harness.remote`, else `cmd`. A record with no `cmd` is refused `NoCmd` for every kind
  (`../harness_runner/gates.rs`), so a new record must carry one.
- `--resume` / `--session` only when a probe run then finds the session (opencode: the probe reads
  `session`, v1, and `session_v2`, v2); never `--continue`. When `Harness.launch` is a shell the
  shell argv is spawned (`cmd` is left alone).
- Stale session ids are the spawn's business: it probes and writes the id back.
- A stored opencode `cmd` is `opencode` plus `--session` / `--agent`; no port (#754).
