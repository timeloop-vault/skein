// Replayed turns: what `session/load` streams back before the live turn.

function svHistoryEvents() {
  const a = svSec("13:41:02");
  const b = svSec("13:44:20");
  const ev = [
    // Turn 1: a question and an answer, no tools.
    svUser("Which crate owns the ACP client, and where does a permission request get answered?", a),
    { sessionUpdate: "current_mode_update", fromModeId: "default", currentModeId: "plan", at: svClock(a + 2), t: a + 2 },
    svAgent(
      "The ACP client lives in **skein-daemon**, under `acp/`. It speaks JSON-RPC lines over any `Read` and `Write` and knows nothing about processes or harnesses. The framing is at crates/skein-daemon/src/acp/wire.rs:42 and the message set is in the [ACP overview](https://agentclientprotocol.com/protocol/overview).\n\nA permission request is answered in two steps:\n\n1. The adapter sends `session/request_permission` and `structured/permissions.rs` parks it.\n2. The view calls the `permissionAnswer` request, which resolves the parked one with the chosen `optionId`.\n\nNothing goes through the agent API, on purpose.",
      a + 21,
    ),
    svTurnEnd("end_turn", 38000, a + 38),

    // The harness was restarted in the terminal; the stream survives it.
    svStream("session_ended"),
    svStream("session_started"),

    // Turn 2: three top-level calls, the last one a sub-agent with two children.
    svUser("How does usage_update reach the status bar today?", b),
    svThought(
      "The status bar mirrors skein://plan-usage, but the context meter is a different path. Check where the daemon folds usage updates before guessing.",
      b + 4,
      5,
    ),
    // A tag this client does not know, kept with its raw payload.
    svUnknown("subagent_update", { sessionUpdate: "subagent_update", toolCallId: "h2-task", phase: "spawned", model: "sonnet" }, b + 7),
    svCall({
      id: "h2-search", kind: "search", tool: "Grep", t: b + 9, dur: 600,
      title: "Grep usage_update", derived: { matches: 9 },
      rawInput: { pattern: "usage_update", path: "crates/skein-daemon/src" },
    }),
    svCall({
      id: "h2-read", kind: "read", tool: "Read", t: b + 12, dur: 300,
      title: "Read crates/skein-daemon/src/structured/events.rs",
      locations: [svLoc("crates/skein-daemon/src/structured/events.rs", 88)],
      derived: { lines: 188 },
      rawInput: { file_path: "crates/skein-daemon/src/structured/events.rs" },
    }),
    svCall({
      id: "h2-task", kind: "think", tool: "Task", t: b + 18, dur: 41000,
      title: "trace the status bar mirror",
      rawInput: { subagent_type: "explore", description: "trace the status bar mirror" },
    }),
    svCall({
      id: "h2-c1", kind: "read", tool: "Read", t: b + 22, dur: 260, parent: "h2-task",
      title: "Read app/src/statusBar/contextMeter.ts", derived: { lines: 74 },
      rawInput: { file_path: "app/src/statusBar/contextMeter.ts" },
    }),
    svCall({
      id: "h2-c2", kind: "search", tool: "Grep", t: b + 31, dur: 420, parent: "h2-task",
      title: "Grep contextUsed", derived: { matches: 6 },
      rawInput: { pattern: "contextUsed", path: "app/src" },
    }),
    svAgent(
      "The meter is folded once, in the daemon (crates/skein-daemon/src/structured/events.rs:96), and the webview only mirrors the result. Issue [#937](https://github.com/timeloop-vault/skein/issues/937) has the design.",
      b + 52,
    ),
    svTurnEnd("end_turn", 72000, b + 72),
  ];
  return ev.map((e) => ({ ...e, replayed: true }));
}

Object.assign(window, { svHistoryEvents });
