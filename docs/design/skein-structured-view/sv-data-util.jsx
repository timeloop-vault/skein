// Sample data helpers. Build ACP-shaped session updates.
//
// NOTE: a real stream delivers `tool_call` first, then `tool_call_update`s
// that patch status/content; the calls below are stored already merged.
// Update tags (`sessionUpdate`) follow #939's HarnessUpdate: the ACP session
// update names plus Skein's own turn_ended, permission_request,
// permission_resolved and unknown. `attached {truncated}`, `live`,
// `session_started`, `session_ended` are stream items (`streamItem`) from the
// daemon stream being built for #938. `durationMs`, `seconds`, `agentType`,
// `startLine` and the timestamps are prototype conveniences, not protocol.
//
// Grouping key: a neutral top-level `parentToolCallId`. The claude adapter
// fills it from `_meta.claudeCode.parentToolUseId`.

function svSec(hms) {
  const [h, m, s] = hms.split(":").map(Number);
  return h * 3600 + m * 60 + s;
}

function svClock(sec) {
  const p = (n) => String(n).padStart(2, "0");
  return `${p(Math.floor(sec / 3600) % 24)}:${p(Math.floor(sec / 60) % 60)}:${p(sec % 60)}`;
}

function svToolMeta(toolName) {
  return { claudeCode: { toolName: toolName || null } };
}

function svUser(text, t) {
  return { sessionUpdate: "user_message_chunk", content: { type: "text", text }, at: svClock(t), t };
}

function svAgent(text, t, o = {}) {
  return {
    sessionUpdate: "agent_message_chunk",
    content: { type: "text", text },
    parentToolCallId: o.parent || null,
    streaming: !!o.streaming,
    at: svClock(t),
    t,
  };
}

function svThought(text, t, seconds) {
  return {
    sessionUpdate: "agent_thought_chunk",
    content: { type: "text", text },
    seconds,
    at: svClock(t),
    t,
  };
}

// o: id, kind, title, tool, t, dur (ms), status, content, locations,
// rawInput, parent, derived ({lines} | {matches}), cancelled, open.
function svCall(o) {
  return {
    sessionUpdate: "tool_call",
    toolCallId: o.id,
    title: o.title,
    kind: o.kind,
    status: o.status || "completed",
    content: o.content || [],
    locations: o.locations || [],
    rawInput: o.rawInput || {},
    parentToolCallId: o.parent || null,
    _meta: svToolMeta(o.tool),
    at: svClock(o.t),
    t: o.t,
    durationMs: o.dur || 0,
    // Prototype-only: a real client derives these from content/rawInput.
    derived: o.derived || {},
    // Prototype-only: the call was running when session/cancel was sent.
    cancelled: !!o.cancelled,
    // Prototype-only: start expanded so the design is visible on load.
    defaultOpen: !!o.open,
  };
}

function svPlan(entries, t) {
  return { sessionUpdate: "plan", entries, at: svClock(t), t };
}

function svPermRow(requestId, t, parent) {
  return { sessionUpdate: "permission_request", requestId, parentToolCallId: parent || null, at: svClock(t), t };
}

function svPermResolved(requestId, optionId, optionName, t, parent) {
  return {
    sessionUpdate: "permission_resolved", requestId, optionId, optionName,
    parentToolCallId: parent || null, at: svClock(t), t,
  };
}

// A tag the client does not know: kept with its raw payload, never dropped.
function svUnknown(tag, raw, t) {
  return { sessionUpdate: "unknown", tag, raw, at: svClock(t), t };
}

// Stream items (not session updates): attached {truncated}, live,
// session_ended, session_started.
function svStream(item, extra) {
  return { streamItem: item, ...(extra || {}) };
}

function svTurnEnd(stopReason, durationMs, t) {
  return { sessionUpdate: "turn_ended", stopReason, durationMs, at: svClock(t), t };
}

function svLoc(path, line) {
  return line ? { path, line } : { path };
}

Object.assign(window, {
  svSec, svClock, svUser, svAgent, svThought, svCall, svPlan, svPermRow, svPermResolved, svUnknown, svStream, svTurnEnd, svLoc,
});
