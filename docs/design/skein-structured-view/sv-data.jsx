// The live turn and the per-scenario assembly.
// Story: a session in a Skein worktree fixing a context meter that shows a
// stale value after compaction.

const SV_FENCE = "```";

const SV_MAIN_TEXT = [
  "## Why the meter goes stale",
  "",
  "The meter folds every `usage_update` with `max`, so after a compaction the smaller, correct value is thrown away. Three things matter:",
  "",
  "- `ContextMeter::apply` in crates/skein-daemon/src/structured/events.rs:96 keeps the largest value it has ever seen.",
  "- Nothing tells the meter that a compaction happened, see crates/skein-daemon/src/structured/session.rs:231.",
  "- The status bar mirrors the same number, so it inherits the bug. Design notes are in https://github.com/timeloop-vault/skein/issues/938.",
  "",
  "This is the fold I am going to change:",
  "",
  SV_FENCE + "rust",
  "pub fn apply(&mut self, used: u64, size: u64) {",
  "    self.used = self.used.max(used); // never moves backwards",
  "    self.size = size;",
  "}",
  SV_FENCE,
  "",
  "I will keep the *max* rule between reports, and take the **next** report as is once a compaction has been marked. First a plan.",
].join("\n");

const SV_FINAL_TEXT = [
  "## Done",
  "",
  "The meter now takes the first report after a compaction as is:",
  "",
  "1. `ContextMeter::mark_compacting` is set from the compaction boundary (crates/skein-daemon/src/structured/session.rs:231).",
  "2. The `PostCompact` hook ping marks it too, for sessions where the boundary is missed (crates/skein-daemon/src/agent_api/phase_tap.rs:64).",
  "",
  "`cargo test -p skein-daemon context_status` passes. `npx biome check .` fails on a file I did not touch, so I left it alone.",
].join("\n");

const SV_STREAMING_TEXT =
  "Explore found one writer and two readers of the meter. The coder is adding the refresh in the hook now, and I will run the daemon tests once it reports back";

const SV_PLAN_ENTRIES = [
  { content: "Find where the meter folds usage_update", priority: "medium", status: "completed" },
  { content: "Write a failing test for the compaction case", priority: "medium", status: "completed" },
  { content: "Take the next report as is after a compaction", priority: "high", status: "in_progress" },
  { content: "Refresh from the PostCompact hook ping", priority: "medium", status: "pending" },
  { content: "Note the new behaviour in docs/structured-mode.md", priority: "low", status: "pending" },
  { content: "Run clippy, fmt and the frontend checks", priority: "medium", status: "pending" },
];
const SV_PLAN_DONE = SV_PLAN_ENTRIES.map((e) => ({ ...e, status: "completed" }));

const SV_TEST_NAMES = [
  "default_limit_when_no_pattern_matches", "limit_from_agent_pattern", "limit_from_default_pattern_order",
  "percent_rounds_down", "percent_caps_at_one_hundred", "unknown_harness_is_not_found",
  "structured_harness_reads_the_meter", "pty_harness_reads_the_transcript", "zero_size_reports_zero_percent",
  "sends_nothing", "token_scopes_the_room", "meter_after_compaction_is_smaller",
  "mail_group_off_does_not_hide_it", "rooms_group_off_does_not_hide_it", "reports_agent_label",
  "reports_size_and_used_together", "archived_room_token_is_refused", "missing_header_is_attribution_only",
  "second_call_sees_new_report", "compaction_then_growth_keeps_max",
];

const SV_TEST_OUT = [
  "   Compiling skein-proto v0.2.0 (/work/skein/crates/skein-proto)",
  "   Compiling skein-git v0.2.0 (/work/skein/crates/skein-git)",
  "   Compiling skein-harness v0.2.0 (/work/skein/crates/skein-harness)",
  "   Compiling skein-daemon v0.2.0 (/work/skein/crates/skein-daemon)",
  "    Finished `test` profile [unoptimized + debuginfo] target(s) in 41.37s",
  "     Running unittests src/lib.rs (target/debug/deps/skein_daemon-5f2c1e90ab31d7c4)",
  "",
  `running ${SV_TEST_NAMES.length} tests`,
  ...SV_TEST_NAMES.map((n) => `test agent_api::verbs::context_status::tests::${n} ... ok`),
  "",
  `test result: ok. ${SV_TEST_NAMES.length} passed; 0 failed; 0 ignored; 0 measured; 2697 filtered out; finished in 0.41s`,
  "",
  "   Doc-tests skein_daemon",
  "",
  "running 0 tests",
  "",
  "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s",
].join("\n");

const SV_BIOME_OUT = [
  "app/src/liveContext/store.ts:212:7 lint/style/useConst  FIXABLE",
  "",
  "  x This let declares a variable that is only assigned once.",
  "",
  "    211 |   const rows = await backfill(roomId);",
  "  > 212 |   let latest = rows.at(-1);",
  "        |       ^^^^^^",
  "",
  "  i 'latest' is never reassigned. Use 'const' instead.",
  "",
  "Checked 412 files in 188ms. Found 1 error.",
].join("\n");

const SV_EVENTS_OLD = [
  "/// The latest context size the adapter reported for a session.",
  "#[derive(Debug, Default, Clone, Copy)]",
  "pub struct ContextMeter {",
  "    used: u64,",
  "    size: u64,",
  "}",
  "",
  "impl ContextMeter {",
  "    /// Fold one `usage_update` into the meter.",
  "    pub fn apply(&mut self, used: u64, size: u64) {",
  "        // Keep the largest value seen so a late, smaller report",
  "        // cannot make the meter jump backwards.",
  "        self.used = self.used.max(used);",
  "        self.size = size;",
  "    }",
  "",
  "    pub fn used(&self) -> u64 {",
  "        self.used",
  "    }",
  "",
  "    pub fn size(&self) -> u64 {",
  "        self.size",
  "    }",
  "",
  "    pub fn percent(&self) -> u8 {",
  "        if self.size == 0 {",
  "            return 0;",
  "        }",
  "        ((self.used * 100) / self.size).min(100) as u8",
  "    }",
  "}",
].join("\n");

const SV_EVENTS_NEW = [
  "/// The latest context size the adapter reported for a session.",
  "#[derive(Debug, Default, Clone, Copy)]",
  "pub struct ContextMeter {",
  "    used: u64,",
  "    size: u64,",
  "    /// Set when a compaction began; the next report is taken as is.",
  "    compacting: bool,",
  "}",
  "",
  "impl ContextMeter {",
  "    /// Fold one `usage_update` into the meter.",
  "    pub fn apply(&mut self, used: u64, size: u64) {",
  "        // A late, smaller report must not move the meter backwards,",
  "        // except right after a compaction, where smaller is the truth.",
  "        let fresh = std::mem::take(&mut self.compacting);",
  "        self.used = if fresh { used } else { self.used.max(used) };",
  "        self.size = size;",
  "    }",
  "",
  "    /// The adapter announced a compaction boundary.",
  "    pub fn mark_compacting(&mut self) {",
  "        self.compacting = true;",
  "    }",
  "",
  "    pub fn used(&self) -> u64 {",
  "        self.used",
  "    }",
  "",
  "    pub fn size(&self) -> u64 {",
  "        self.size",
  "    }",
  "",
  "    pub fn percent(&self) -> u8 {",
  "        if self.size == 0 {",
  "            return 0;",
  "        }",
  "        ((self.used * 100) / self.size).min(100) as u8",
  "    }",
  "}",
].join("\n");

// scenario: "permission" | "running" | "idle" | "cancelled"
function svMainTurn(scenario) {
  const T = SV_T0;
  const cancelled = scenario === "cancelled";
  const idle = scenario === "idle";
  const ev = [
    { sessionUpdate: "available_commands_update", availableCommands: SV_COMMANDS, at: svClock(T), t: T },
    { sessionUpdate: "current_mode_update", currentModeId: SV_MODES.current, at: svClock(T), t: T },
    { sessionUpdate: "usage_update", used: SV_USAGE.used, size: SV_USAGE.size, at: svClock(T), t: T },
    svUser("The context meter in the status bar shows a stale value after compaction: it still says 92% after /compact. Find out why and fix it. Use sub-agents for the wide search and run the daemon tests when you are done.", T),
    svThought("The meter is probably folded in the daemon, and a max() somewhere would explain a value that never goes down. Look at context_status first, then at the fold itself, before sending anyone out to search.", T + 3, 6),
    svAgent(SV_MAIN_TEXT, T + 10),
    svCall({
      id: "main-read-1", kind: "read", tool: "Read", t: T + 30, dur: 280,
      title: "Read crates/skein-daemon/src/agent_api/verbs/context_status.rs",
      locations: [svLoc("crates/skein-daemon/src/agent_api/verbs/context_status.rs")],
      derived: { lines: 126 }, rawInput: { file_path: "crates/skein-daemon/src/agent_api/verbs/context_status.rs" },
    }),
    svCall({
      id: "main-read-2", kind: "read", tool: "Read", t: T + 34, dur: 240,
      title: "Read crates/skein-daemon/src/structured/events.rs",
      locations: [svLoc("crates/skein-daemon/src/structured/events.rs", 88)],
      derived: { lines: 188 }, rawInput: { file_path: "crates/skein-daemon/src/structured/events.rs" },
    }),
    svCall({
      id: "main-search", kind: "search", tool: "Grep", t: T + 40, dur: 610,
      title: "Grep ContextMeter", derived: { matches: 11 },
      rawInput: { pattern: "ContextMeter", path: "crates/skein-daemon/src" },
    }),
    svPlan(SV_PLAN_ENTRIES, T + 55),
    svCall({
      id: "main-edit", kind: "edit", tool: "Edit", t: T + 80, dur: 1300, open: true,
      title: "Edit crates/skein-daemon/src/structured/events.rs",
      locations: [svLoc("crates/skein-daemon/src/structured/events.rs", 96)],
      content: [{ type: "diff", path: "crates/skein-daemon/src/structured/events.rs", oldText: SV_EVENTS_OLD, newText: SV_EVENTS_NEW, startLine: 88 }],
      rawInput: { file_path: "crates/skein-daemon/src/structured/events.rs" },
    }),
    svCall({
      id: "main-test", kind: "execute", tool: "Bash", t: T + 95, dur: 31000, open: true,
      title: "cargo test -p skein-daemon context_status",
      content: [{ type: "terminal", output: SV_TEST_OUT, exitCode: 0 }],
      rawInput: { command: "cargo test -p skein-daemon context_status" },
    }),
    svCall({
      id: "main-biome", kind: "execute", tool: "Bash", t: T + 135, dur: 4200, status: "failed",
      title: "npx biome check .",
      content: [{ type: "terminal", output: SV_BIOME_OUT, exitCode: 1 }],
      rawInput: { command: "npx biome check ." },
    }),
  ];
  const explore = svExploreCalls();
  const coder = svCoderCalls(scenario);
  const kids = [...explore.slice(1), ...coder.slice(1)].sort((a, b) => a.t - b.t);
  ev.push(explore[0], coder[0], ...kids);
  if (scenario === "running") ev.push(svAgent(SV_STREAMING_TEXT, T + 290, { streaming: true }));
  if (scenario === "permission") ev.push(svPermRow("perm-b", T + 292));
  if (idle) {
    ev.push(svPlan(SV_PLAN_DONE, T + 320), svAgent(SV_FINAL_TEXT, T + 322), svTurnEnd("end_turn", 330000, T + 330));
  }
  if (cancelled) ev.push(svTurnEnd("cancelled", 268000, T + 268));
  return ev;
}

function svEventsFor(scenario) {
  const hist = svHistoryEvents();
  // The stream: attached, replayed history, live, then the current turn.
  // Only the replay scenario shows a truncated history.
  const head = [svStream("attached", { truncated: scenario === "replay" }), ...hist, svStream("live")];
  return scenario === "replay" ? head : [...head, ...svMainTurn(scenario)];
}

Object.assign(window, { svEventsFor });
