// The long tree: two sub-agents launched in parallel by the current turn.
// Children carry parentToolCallId = the sub-agent's id.

const SV_T0 = svSec("14:12:10"); // start of the current turn
const SV_EXPLORE = "toolu_explore";
const SV_CODER = "toolu_coder";

// [kind, target, scope-or-lines, count]
const SV_EXPLORE_STEPS = [
  ["search", "usage_update", "crates", 14],
  ["read", "crates/skein-daemon/src/acp/wire.rs", "", 212],
  ["read", "crates/skein-daemon/src/acp/mod.rs", "", 64],
  ["read", "crates/skein-daemon/src/structured/events.rs", "", 188],
  ["search", "ContextMeter", "crates", 11],
  ["read", "crates/skein-daemon/src/structured/session.rs", "", 340],
  ["read", "crates/skein-daemon/src/agent_api/verbs/context_status.rs", "", 126],
  ["search", "context_status", "app/src", 7],
  ["read", "app/src/statusBar/contextMeter.ts", "", 74],
  ["read", "app/src/statusBar/StatusBar.tsx", "", 281],
  ["search", "contextUsed", "app/src", 6],
  ["read", "app/src/phaseMirror.ts", "", 158],
  ["search", "usage_update", "docs", 5],
  ["read", "docs/structured-mode.md", "", 142],
  ["read", "docs/context-limit-nudge.md", "", 97],
  ["search", "compact", "crates/skein-daemon/src/structured", 8],
  ["read", "crates/skein-daemon/src/harness_events_claude/mod.rs", "", 301],
  ["search", "PostCompact", "crates", 3],
  ["read", "crates/skein-daemon/src/agent_api/phase_tap.rs", "", 119],
  ["read", "crates/skein-daemon/src/prompt_delivery/context_nudge.rs", "", 203],
];

function svExploreCalls() {
  const parent = svCall({
    id: SV_EXPLORE, kind: "think", tool: "Task", t: SV_T0 + 150, dur: 112000,
    title: "find every reader of usage_update",
    rawInput: { subagent_type: "explore", description: "find every reader of usage_update" },
  });
  const kids = SV_EXPLORE_STEPS.map(([kind, target, scope, n], i) => {
    const t = SV_T0 + 154 + i * 5;
    if (kind === "search") {
      return svCall({
        id: `ex-${i + 1}`, kind, tool: "Grep", t, dur: 500 + i * 20, parent: SV_EXPLORE,
        title: `Grep ${target}`, derived: { matches: n },
        rawInput: { pattern: target, path: scope },
      });
    }
    return svCall({
      id: `ex-${i + 1}`, kind, tool: "Read", t, dur: 200 + i * 10, parent: SV_EXPLORE,
      title: `Read ${target}`, derived: { lines: n },
      locations: [svLoc(target)], rawInput: { file_path: target },
    });
  });
  return [parent, ...kids];
}

const SV_SESSION_OLD = [
  "            SessionUpdate::UsageUpdate { used, size } => {",
  "                self.meter.apply(used, size);",
  "                self.emit(StructuredEvent::Usage(self.meter));",
  "            }",
  "            SessionUpdate::CurrentModeUpdate { mode_id } => {",
  "                self.mode = mode_id;",
  "                self.emit(StructuredEvent::Mode(self.mode.clone()));",
  "            }",
].join("\n");

const SV_SESSION_NEW = [
  "            SessionUpdate::UsageUpdate { used, size } => {",
  "                self.meter.apply(used, size);",
  "                self.emit(StructuredEvent::Usage(self.meter));",
  "            }",
  "            SessionUpdate::CompactBoundary => {",
  "                // The next usage_update is the post-compaction size.",
  "                self.meter.mark_compacting();",
  "            }",
  "            SessionUpdate::CurrentModeUpdate { mode_id } => {",
  "                self.mode = mode_id;",
  "                self.emit(StructuredEvent::Mode(self.mode.clone()));",
  "            }",
].join("\n");

const SV_TAP_OLD = [
  "        match hook.event.as_str() {",
  '            "PermissionRequest" => self.permission(hook),',
  '            "Stop" => self.turn_end(hook),',
  "            _ => {}",
  "        }",
].join("\n");

const SV_TAP_NEW = [
  "        match hook.event.as_str() {",
  '            "PermissionRequest" => self.permission(hook),',
  '            "Stop" => self.turn_end(hook),',
  '            "PostCompact" => self.compacted(hook),',
  "            _ => {}",
  "        }",
].join("\n");

const SV_CODER_TEST_OUT = [
  "   Compiling skein-daemon v0.2.0 (/work/skein/crates/skein-daemon)",
  "    Finished `test` profile [unoptimized + debuginfo] target(s) in 14.82s",
  "     Running unittests src/lib.rs (target/debug/deps/skein_daemon-5f2c1e90ab31d7c4)",
  "",
  "running 3 tests",
  "test structured::events::tests::meter_keeps_max_between_reports ... ok",
  "test structured::events::tests::meter_takes_next_report_after_compaction ... ok",
  "test structured::session::tests::compact_boundary_marks_the_meter ... ok",
  "",
  "test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 2714 filtered out; finished in 0.02s",
].join("\n");

// scenario: "running" | "permission" (coder still going), "idle" (done),
// "cancelled" (cut at the fifth child).
function svCoderCalls(scenario) {
  const T = SV_T0 + 160;
  const done = scenario === "idle";
  const live = scenario === "running" || scenario === "permission";
  const rd = (n, path, lines, k) => svCall({
    id: `co-${n}`, kind: "read", tool: "Read", t: T + k * 14, dur: 300, parent: SV_CODER,
    title: `Read ${path}`, derived: { lines }, locations: [svLoc(path)], rawInput: { file_path: path },
  });
  const sr = (n, pattern, scope, matches, k, extra = {}) => svCall({
    id: `co-${n}`, kind: "search", tool: "Grep", t: T + k * 14, dur: 450, parent: SV_CODER,
    title: `Grep ${pattern}`, derived: { matches }, rawInput: { pattern, path: scope }, ...extra,
  });
  const kids = [
    rd(1, "crates/skein-daemon/src/agent_api/verbs/context_status.rs", 126, 0),
    rd(2, "crates/skein-daemon/src/structured/events.rs", 188, 1),
    sr(3, "PostCompact", "crates", 3, 2),
    rd(4, "crates/skein-daemon/src/agent_api/phase_tap.rs", 119, 3),
    scenario === "cancelled"
      ? sr(5, "compact_boundary", "crates/skein-daemon/src", 0, 4, { status: "failed", cancelled: true })
      : sr(5, "compact_boundary", "crates/skein-daemon/src", 4, 4),
  ];
  if (scenario !== "cancelled") {
    kids.push(
      svAgent("The meter needs a compaction mark first, then the hook ping can ask for a refresh. Editing session.rs, then phase_tap.rs.", T + 5 * 14 + 4, { parent: SV_CODER }),
      svCall({
        id: "co-6", kind: "edit", tool: "Edit", t: T + 6 * 14, dur: 900, parent: SV_CODER,
        title: "Edit crates/skein-daemon/src/structured/session.rs",
        locations: [svLoc("crates/skein-daemon/src/structured/session.rs", 231)],
        content: [{ type: "diff", path: "crates/skein-daemon/src/structured/session.rs", oldText: SV_SESSION_OLD, newText: SV_SESSION_NEW, startLine: 228 }],
        rawInput: { file_path: "crates/skein-daemon/src/structured/session.rs" },
      }),
      svPermRow("perm-a", T + 7 * 14 - 6, SV_CODER),
      svPermResolved("perm-a", "allow_once", "Allow once", T + 7 * 14 - 3, SV_CODER),
      svCall({
        id: "co-7", kind: "edit", tool: "Edit", t: T + 7 * 14, dur: 1100, parent: SV_CODER,
        title: "Edit crates/skein-daemon/src/agent_api/phase_tap.rs",
        locations: [svLoc("crates/skein-daemon/src/agent_api/phase_tap.rs", 64)],
        content: [{ type: "diff", path: "crates/skein-daemon/src/agent_api/phase_tap.rs", oldText: SV_TAP_OLD, newText: SV_TAP_NEW, startLine: 61 }],
        rawInput: { file_path: "crates/skein-daemon/src/agent_api/phase_tap.rs" },
      }),
      rd(8, "crates/skein-daemon/src/structured/session.rs", 352, 8),
      svCall({
        id: "co-9", kind: "execute", tool: "Bash", t: T + 9 * 14, parent: SV_CODER,
        title: "cargo test -p skein-daemon structured::",
        status: live ? "in_progress" : "completed", dur: live ? 0 : 22000,
        content: live ? [] : [{ type: "terminal", output: SV_CODER_TEST_OUT, exitCode: 0 }],
        rawInput: { command: "cargo test -p skein-daemon structured::" },
      }),
    );
  }
  const parent = svCall({
    id: SV_CODER, kind: "think", tool: "Task", t: SV_T0 + 151,
    status: done ? "completed" : live ? "in_progress" : "failed",
    cancelled: scenario === "cancelled",
    dur: done ? 168000 : scenario === "cancelled" ? 117000 : 0,
    title: "add the post-compaction refresh",
    rawInput: { subagent_type: "coder", description: "add the post-compaction refresh" },
  });
  return [parent, ...kids];
}

Object.assign(window, { SV_T0, SV_EXPLORE, SV_CODER, svExploreCalls, svCoderCalls });
