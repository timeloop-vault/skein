// Data for step 2 (header, permission dock, prompt box). Not rendered by
// the transcript, except that SV_PERMISSIONS decides the permission rows.

const SV_PERMISSIONS = [
  {
    // (a) answered: a sub-agent edit.
    requestId: "perm-a",
    toolCallId: "co-7",
    title: "Edit crates/skein-daemon/src/agent_api/phase_tap.rs",
    toolName: "Edit",
    agentId: "toolu_coder",
    agentType: "coder",
    openedAtMs: 1,
    answeredOptionId: "allow_once",
    toolCall: {
      toolCallId: "co-7",
      kind: "edit",
      status: "pending",
      title: "Edit crates/skein-daemon/src/agent_api/phase_tap.rs",
      locations: [{ path: "crates/skein-daemon/src/agent_api/phase_tap.rs", line: 64 }],
      content: [{
        type: "diff",
        path: "crates/skein-daemon/src/agent_api/phase_tap.rs",
        oldText: SV_TAP_OLD,
        newText: SV_TAP_NEW,
        startLine: 61,
      }],
    },
    options: [
      { optionId: "allow_once", name: "Allow once", kind: "allow_once" },
      { optionId: "allow_always", name: "Always allow edits in this session", kind: "allow_always" },
      { optionId: "reject_once", name: "Reject", kind: "reject_once" },
    ],
  },
  {
    // (b) pending: the main session, an unusual set of five options.
    requestId: "perm-b",
    toolCallId: "main-push",
    title: "git push --force-with-lease origin skein/938-structured-view-prototyp",
    toolName: "Bash",
    agentId: null,
    agentType: null,
    openedAtMs: 2,
    answeredOptionId: null,
    toolCall: {
      toolCallId: "main-push",
      kind: "execute",
      status: "pending",
      title: "git push --force-with-lease origin skein/938-structured-view-prototyp",
      locations: [],
      content: [{
        type: "content",
        text: "Push the branch, replacing the remote tip only if it still matches what was last fetched.",
      }],
      rawInput: { command: "git push --force-with-lease origin skein/938-structured-view-prototyp" },
    },
    options: [
      { optionId: "allow_once", name: "Allow once", kind: "allow_once" },
      { optionId: "allow_always_prefix", name: "Always allow `git push:*` in this worktree", kind: "allow_always" },
      { optionId: "allow_always_session", name: "Always allow for this session", kind: "allow_always" },
      { optionId: "reject_once", name: "Reject", kind: "reject_once" },
      { optionId: "reject_with_note", name: "Reject, and tell Claude what to do instead", kind: "reject_once" },
    ],
  },
];

const SV_COMMANDS = [
  { name: "compact", description: "Free up context by summarizing the conversation so far", input: { hint: "optional instructions" } },
  { name: "context", description: "Show what is using the context window", input: null },
  { name: "review", description: "Review a pull request", input: { hint: "PR number or URL" } },
  { name: "init", description: "Create a CLAUDE.md for this repository", input: null },
  { name: "model", description: "Switch the model for this session", input: { hint: "model name" } },
  { name: "agents", description: "List and manage sub-agents", input: null },
  { name: "mcp", description: "Show MCP servers and their tools", input: null },
  { name: "memory", description: "Edit the memory files Claude loads", input: null },
  { name: "cost", description: "Show token usage for this session", input: null },
  { name: "clear", description: "Start a new conversation with empty context", input: null },
  { name: "skein:skein-review", description: "Work through the open review comments in this room", input: null },
  { name: "git-workflow", description: "Branch naming, commit subject and body, trailers", input: null },
  { name: "pr-workflow", description: "Open and land a pull request the way this repo does", input: { hint: "issue number" } },
  { name: "worktree-sweep", description: "Remove merged worktrees and their branches", input: null },
];

const SV_MODES = {
  current: "default",
  available: [
    { id: "default", label: "Default", description: "Ask before edits and commands" },
    { id: "acceptEdits", label: "Accept edits", description: "Edits go through, commands still ask" },
    { id: "plan", label: "Plan", description: "Read and plan only, no changes" },
    { id: "auto", label: "Auto", description: "A classifier approves routine actions" },
    { id: "bypassPermissions", label: "Bypass permissions", description: "Never ask. Use in a throwaway worktree only" },
  ],
};

const SV_MODELS = {
  current: "claude-opus-5-5",
  available: [
    { modelId: "claude-fable-5-2", name: "Fable 5.2", description: "Most capable, slower" },
    { modelId: "claude-opus-5-5", name: "Opus 5.5", description: "Strong default for coding" },
    { modelId: "claude-sonnet-5-5", name: "Sonnet 5.5", description: "Fast, lower cost" },
  ],
};

const SV_USAGE = { used: 118400, size: 200000 };

Object.assign(window, { SV_PERMISSIONS, SV_COMMANDS, SV_MODES, SV_MODELS, SV_USAGE });
