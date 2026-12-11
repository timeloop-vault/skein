# Spike #935: ACP client and A2A server around Claude Code

Throwaway research code for issue #935. It is committed on a throwaway
branch for review and never merges. It is plain Node ESM (`.mjs`), with no
build step and no tests.

## What is here

- `acp-client/` is an ACP client that drives the Claude Code adapter
  `@agentclientprotocol/claude-agent-acp` over stdio. It uses
  `@agentclientprotocol/sdk` and logs every raw protocol line, in both
  directions, to `logs/`.
  - `client.mjs` runs the main scenarios (`run`, `sub`, `reopen`).
  - `followup.mjs` runs the follow-up probes (`1A`, `1B`, `2`, `3`, `3load`).
  - `analyze.mjs` and `peek.mjs` summarise or grep a log; `ping-mcp.mjs` is a
    tiny MCP server used by the scenarios.
- `a2a/` is an A2A v1.0 server (`@a2a-js/sdk`) in front of one ACP adapter
  session, plus a driver.
  - `server.mjs` maps one A2A `contextId` to one ACP session, and one A2A task
    to one prompt turn.
  - `driver.mjs` is a separate A2A client process with scenarios `a` to `h`.
  - `run.mjs` starts the server on a random localhost port with a random bearer
    token, then runs the driver.

## Prerequisites

- Node 20 or newer.
- A logged-in Claude Code on this machine.
- The scripts spend your own Claude plan quota. Do not set `ANTHROPIC_API_KEY`;
  the scripts remove it from the child environment on purpose.
- When you run them from an agent's shell (for example a Claude Code
  session), remove the `CLAUDE_CODE_*` and `CLAUDECODE` variables from the
  environment first, or the adapter's Claude Code inherits that session's
  state (found in #937).

Pinned versions used: adapter 0.117.0, `@agentclientprotocol/sdk` 2.14.0,
`@a2a-js/sdk` 1.3.0.

## Rerun

Each folder has its own dependencies. Sandbox folders (`sandbox-repo`,
`sandbox-followup`, `sandbox-a2a`) and `logs/` are created next to the
two folders, with small seed files, when missing.

    cd acp-client
    npm install
    node client.mjs run            # also: sub, reopen <sid>
    node followup.mjs 1A           # also: 1B, 2, 3, 3load <sid>
    node analyze.mjs ../logs/<file>.jsonl

    cd ../a2a
    npm install
    node run.mjs                   # all scenarios; or node run.mjs a,b,c

Notes:

- `reopen <sid>` and `3load <sid>` need a session id printed by an earlier run.
- `followup.mjs 2` needs `SKEIN_PLUGIN_DIR` set to the path of a Claude Code
  plugin folder and stops with a message when it is unset.
- `3` and `3load` need `opencode` on PATH.
- `followup.mjs 4` needs `hermes` on PATH.

## WARNING

The files in `logs/` contain your account email, local absolute paths and
session identifiers. They are git-ignored here. Do not share or commit them,
and scrub them before quoting anything.
