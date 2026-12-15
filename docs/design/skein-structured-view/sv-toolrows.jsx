// Tool-call rows, sub-agent groups, plan rows and permission rows. Uses
// Live Context's row grid (see sv-transcript.css).

const SV_KINDS = {
  read: { glyph: "◌", cls: "k-read", label: "read" },
  edit: { glyph: "✎", cls: "k-edit", label: "edit" },
  execute: { glyph: "$", cls: "k-bash", label: "" },
  search: { glyph: "⌕", cls: "k-search", label: "grep" },
  think: { glyph: "✦", cls: "k-agent", label: "think" },
  other: { glyph: "·", cls: "k-other", label: "" },
};

function svDur(ms) {
  if (!ms) return "";
  if (ms < 1000) return `${ms} ms`;
  const s = Math.round(ms / 100) / 10;
  if (s < 10) return `${s.toFixed(1)} s`;
  const whole = Math.round(ms / 1000);
  if (whole < 60) return `${whole} s`;
  return `${Math.floor(whole / 60)}m ${String(whole % 60).padStart(2, "0")}s`;
}

function svIsAgent(ev) {
  return ev._meta && ev._meta.claudeCode && ev._meta.claudeCode.toolName === "Task";
}

function svParentOf(ev) {
  return ev.parentToolCallId || null;
}

function SvLocations({ locations }) {
  const withLine = (locations || []).filter((l) => l.line);
  if (!withLine.length) return null;
  return (
    <div className="sv-locs">
      {withLine.map((l) => (
        <SvFileRef key={`${l.path}:${l.line}`} text={`${l.path}:${l.line}`} />
      ))}
    </div>
  );
}

function SvContent({ content }) {
  return (
    <div className="sv-expanded">
      {content.map((c, i) => {
        if (c.type === "diff") return <SvDiff key={i} path={c.path} oldText={c.oldText} newText={c.newText} startLine={c.startLine} />;
        if (c.type === "terminal") return <SvPreview key={i} label="terminal" text={c.output} exit={c.exitCode} />;
        return <SvPreview key={i} label="output" text={c.text} />;
      })}
    </div>
  );
}

// One tool call. `group` is set when this row heads a sub-agent group.
function SvToolRow({ ev, group }) {
  const [open, setOpen] = React.useState(!!ev.defaultOpen && !ev.replayed);
  const k = SV_KINDS[ev.kind] || SV_KINDS.other;
  const agent = svIsAgent(ev);
  const raw = ev.rawInput || {};
  const failed = ev.status === "failed";
  const hasContent = ev.content.length > 0;
  const clickable = hasContent || !!group;
  const expanded = group ? group.open : open;
  const toggle = group ? group.toggle : () => setOpen(!open);

  let tool = k.label;
  let target = raw.file_path || raw.command || ev.title;
  let arg = null;
  if (ev.kind === "search") { arg = raw.pattern; target = raw.path ? `in ${raw.path}` : ""; }
  if (agent) { tool = "sub-agent"; target = raw.description || ev.title; }

  let right = null;
  if (ev.status === "pending") right = "queued";
  else if (agent && group) {
    right = (
      <span>
        {group.count} calls
        {ev.durationMs ? ` · ${svDur(ev.durationMs)}` : ""}
      </span>
    );
  } else if (ev.kind === "read" && ev.derived.lines) right = `${ev.derived.lines} ln`;
  else if (ev.kind === "search" && ev.derived.matches !== undefined) right = `${ev.derived.matches} matches`;
  else if (ev.kind === "edit") {
    const s = svDiffStats(ev.content);
    right = <span><span className="sv-delta-add">+{s.add}</span> <span className="sv-delta-del">−{s.del}</span></span>;
  } else if (ev.kind === "execute" && ev.durationMs) right = svDur(ev.durationMs);

  const cls = ["sv-row", k.cls, `sv-s-${ev.status}`, failed ? "k-error" : "", clickable ? "clickable" : ""].join(" ");
  return (
    <div className="sv-call">
      <div
        className={cls}
        onClick={clickable ? toggle : undefined}
        onKeyDown={clickable ? (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); toggle(); } } : undefined}
        role={clickable ? "button" : undefined}
        tabIndex={clickable ? 0 : undefined}
        aria-expanded={clickable ? expanded : undefined}
      >
        <span className="sv-time">{ev.at}</span>
        <span className="sv-glyph">{failed ? "✕" : k.glyph}</span>
        <span className="sv-gist">
          <span className="sv-chev">{clickable ? (expanded ? "▾" : "▸") : ""}</span>
          {tool ? <span className="sv-tool">{tool} </span> : null}
          {agent && raw.subagent_type ? <span className="sv-pill sv-agentpill">{raw.subagent_type}</span> : null}
          {arg ? <span className="sv-arg">{arg} </span> : null}
          <span className="sv-target">{target}</span>
          {failed ? <span className="sv-err-text"> · {ev.cancelled ? "cancelled" : "failed"}</span> : null}
        </span>
        <span className="sv-right">
          {ev.status === "in_progress" ? <span className="sv-spin" title="running" /> : null}
          {right}
        </span>
      </div>
      {!group ? <SvLocations locations={ev.locations} /> : null}
      {!group && open && hasContent ? <SvContent content={ev.content} /> : null}
    </div>
  );
}

function SvNestedMsg({ ev }) {
  return (
    <div className="sv-row sv-nested">
      <span className="sv-time">{ev.at}</span>
      <span className="sv-glyph">·</span>
      <span className="sv-gist sv-dim">{ev.content.text}</span>
      <span className="sv-right" />
    </div>
  );
}

function SvPermissionRow({ ev, resolved }) {
  const req = (window.SV_PERMISSIONS || []).find((p) => p.requestId === ev.requestId);
  const answered = !!(req && resolved);
  let text = "waiting for you";
  if (answered) {
    // The option name as the request offered it, verbatim.
    const opt = (ev.options || req.options || []).find((o) => o.optionId === resolved.optionId);
    const tc = req.toolCall || {};
    const first = (tc.locations || [])[0];
    const what = first ? `${tc.kind} ${first.path.split("/").pop()}` : `${tc.kind} ${req.title}`;
    text = `${what} · ${opt?.name ?? resolved.optionName ?? "answered"}${req.agentType ? ` · ${req.agentType}` : ""}`;
  }
  return (
    <div className={`sv-row k-perm${answered ? "" : " pending"}`}>
      <span className="sv-time">{ev.at}</span>
      <span className="sv-glyph">!</span>
      <span className="sv-gist">
        <span className="sv-tool">permission · </span>
        <span className={answered ? "sv-target" : "sv-perm-wait"}>{text}</span>
      </span>
      <span className="sv-right" />
    </div>
  );
}

// current_mode_update: Live Context's quiet permission-mode row.
function SvModeRow({ ev }) {
  return (
    <div className="sv-row k-mode">
      <span className="sv-time">{ev.at}</span>
      <span className="sv-glyph">⏵</span>
      <span className="sv-gist">mode · {ev.fromModeId} → {ev.currentModeId}</span>
      <span className="sv-right" />
    </div>
  );
}

// An update tag this client does not know: shown, never dropped.
function SvUnknownRow({ ev }) {
  const [open, setOpen] = React.useState(false);
  const toggle = () => setOpen(!open);
  return (
    <div className="sv-call">
      <div
        className="sv-row k-other clickable"
        onClick={toggle}
        role="button"
        tabIndex={0}
        aria-expanded={open}
        onKeyDown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); toggle(); } }}
      >
        <span className="sv-time">{ev.at}</span>
        <span className="sv-glyph">·</span>
        <span className="sv-gist">
          <span className="sv-chev">{open ? "▾" : "▸"}</span>
          <span className="sv-tool">unknown update </span>
          <span className="sv-target sv-mono">{ev.tag}</span>
        </span>
        <span className="sv-right">not rendered</span>
      </div>
      {open ? (
        <div className="sv-expanded">
          <SvPreview label="raw" text={JSON.stringify(ev.raw, null, 2)} />
        </div>
      ) : null}
    </div>
  );
}

function SvPlanRow({ ev }) {
  const [open, setOpen] = React.useState(false);
  const done = ev.entries.filter((e) => e.status === "completed").length;
  const mark = { completed: "✓", in_progress: "▸", pending: "○" };
  return (
    <div className="sv-call">
      <div
        className="sv-row k-plan clickable"
        onClick={() => setOpen(!open)}
        role="button"
        tabIndex={0}
        aria-expanded={open}
        onKeyDown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); setOpen(!open); } }}
      >
        <span className="sv-time">{ev.at}</span>
        <span className="sv-glyph">☰</span>
        <span className="sv-gist">
          <span className="sv-chev">{open ? "▾" : "▸"}</span>
          <span className="sv-tool">plan updated · </span>
          <span className="sv-target">{done}/{ev.entries.length} done</span>
        </span>
        <span className="sv-right">→ Plan card</span>
      </div>
      {open ? (
        <div className="sv-expanded">
          <ul className="sv-planlist">
            {ev.entries.map((e, i) => (
              <li key={i} className={`sv-pl-${e.status}`}>
                <span className="sv-plmark">{mark[e.status]}</span>
                <span>{e.content}</span>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
    </div>
  );
}

const SV_ELIDE_OVER = 8;

// Dispatch for anything that can sit inside a group. `childrenOf` maps a
// tool call id to the updates whose parentToolCallId is that id.
// `childrenOf.__resolved` maps a requestId to its permission_resolved.
function SvItem({ ev, childrenOf }) {
  if (ev.sessionUpdate === "permission_request") {
    return <SvPermissionRow ev={ev} resolved={(childrenOf.__resolved || {})[ev.requestId]} />;
  }
  if (ev.sessionUpdate === "unknown") return <SvUnknownRow ev={ev} />;
  if (ev.sessionUpdate === "current_mode_update") return <SvModeRow ev={ev} />;
  if (ev.sessionUpdate === "agent_message_chunk") return <SvNestedMsg ev={ev} />;
  if (ev.sessionUpdate === "plan") return <SvPlanRow ev={ev} />;
  if (ev.sessionUpdate === "tool_call") {
    const kids = childrenOf[ev.toolCallId];
    return kids ? <SvGroup ev={ev} kids={kids} childrenOf={childrenOf} /> : <SvToolRow ev={ev} />;
  }
  return null;
}

function SvGroup({ ev, kids, childrenOf }) {
  const running = ev.status === "in_progress" || ev.status === "pending";
  // Open while running, and when a cancel cut it short (so the failed child shows).
  const [open, setOpen] = React.useState((running || ev.cancelled) && !ev.replayed);
  const [showAll, setShowAll] = React.useState(false);
  const calls = kids.filter((c) => c.sessionUpdate === "tool_call");
  const last = calls[calls.length - 1];
  const hidden = kids.length - 2 * 3;
  const elide = !showAll && kids.length > SV_ELIDE_OVER;
  const item = (c, i) => <SvItem key={c.toolCallId || c.requestId || `${c.at}-${i}`} ev={c} childrenOf={childrenOf} />;
  return (
    <div className="sv-group">
      <SvToolRow ev={ev} group={{ open, count: calls.length, toggle: () => setOpen(!open) }} />
      {!open && last ? (
        <div className="sv-gsum">
          last: <span className="sv-gsum-t">{last.title}</span>
          {last.status === "failed" ? <span className="sv-err-text"> · {last.cancelled ? "cancelled" : "failed"}</span> : null}
        </div>
      ) : null}
      {open ? (
        <div className="sv-children">
          {elide ? (
            <>
              {kids.slice(0, 3).map(item)}
              <button type="button" className="sv-more" onClick={() => setShowAll(true)}>
                show {hidden} more
              </button>
              {kids.slice(-3).map((c, i) => item(c, i + 1000))}
            </>
          ) : (
            kids.map(item)
          )}
          {showAll && kids.length > SV_ELIDE_OVER ? (
            <button type="button" className="sv-more" onClick={() => setShowAll(false)}>show fewer</button>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}

// The same row for places outside the transcript (the Activity card).
function SvToolRowCompact({ ev }) {
  return <SvToolRow ev={{ ...ev, defaultOpen: false }} />;
}

Object.assign(window, { SvToolRowCompact, SvModeRow, SvItem, SvGroup, SvToolRow, svDur, svParentOf, SvPlanRow, SvPermissionRow, SvUnknownRow });
