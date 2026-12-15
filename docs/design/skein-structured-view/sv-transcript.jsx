// The transcript: turns the update stream into rows. State comes from the
// SvState context (sv-app.jsx), read at render time.

function SvUserMsg({ ev }) {
  return (
    <div className="sv-row k-user">
      <span className="sv-time">{ev.at}</span>
      <span className="sv-glyph">›</span>
      <span className="sv-gist sv-usertext">{ev.content.text}</span>
      <span className="sv-right" />
    </div>
  );
}

function SvAgentMsg({ ev }) {
  return (
    <div className="sv-msg">
      <span className="sv-time">{ev.at}</span>
      <span className="sv-glyph" />
      <SvMarkdown text={ev.content.text} caret={ev.streaming} />
    </div>
  );
}

function SvThought({ ev }) {
  const [open, setOpen] = React.useState(false);
  return (
    <div className="sv-call">
      <div
        className="sv-row k-thought clickable"
        onClick={() => setOpen(!open)}
        role="button"
        tabIndex={0}
        aria-expanded={open}
        onKeyDown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); setOpen(!open); } }}
      >
        <span className="sv-time">{ev.at}</span>
        <span className="sv-glyph">{open ? "▾" : "▸"}</span>
        <span className="sv-gist">thought · {ev.seconds} s</span>
        <span className="sv-right" />
      </div>
      {open ? <div className="sv-thoughttext">{ev.content.text}</div> : null}
    </div>
  );
}

function SvTurnSep({ ev, calls }) {
  const cancelled = ev.stopReason === "cancelled";
  const parts = [ev.stopReason, svDur(ev.durationMs)];
  if (calls) parts.push(`${calls} tool ${calls === 1 ? "call" : "calls"}`);
  return (
    <div className={`sv-turnsep${cancelled ? " cancelled" : ""}`}>
      <span className="sv-ts-line" />
      <span className="sv-ts-text">{parts.join(" · ")}</span>
      <span className="sv-ts-line" />
    </div>
  );
}

function SvReplayDivider({ turns }) {
  return (
    <div className="sv-replaydiv">
      <span className="sv-ts-line" />
      <span className="sv-ts-text">replayed from session · {turns} earlier {turns === 1 ? "turn" : "turns"}</span>
      <span className="sv-ts-line" />
    </div>
  );
}

// session_ended + session_started: the harness restarted, the stream survived.
function SvRestartDivider() {
  return (
    <div className="sv-replaydiv">
      <span className="sv-ts-line" />
      <span className="sv-ts-text">harness restarted · same conversation · back from terminal</span>
      <span className="sv-ts-line" />
    </div>
  );
}

// attached.truncated: the daemon's replay log no longer reaches the start.
function SvTruncatedNotice() {
  return (
    <div className="sv-row sv-truncated">
      <span className="sv-time" />
      <span className="sv-glyph">·</span>
      <span className="sv-gist sv-dim">
        earlier history not loaded · this view starts mid-conversation · the terminal shows all of it
      </span>
      <span className="sv-right" />
    </div>
  );
}

const SV_RENDERED = new Set([
  "user_message_chunk", "agent_message_chunk", "agent_thought_chunk",
  "tool_call", "plan", "permission_request", "turn_ended", "unknown", "current_mode_update",
]);

// available_commands_update and usage_update are in the stream but belong to
// the header and prompt box, not the transcript. current_mode_update is a
// quiet row.
// permission_resolved folds into its permission_request row. Stream items
// (`streamItem`) stay in `top` so the dividers sit where they arrived.
function svLayout(events) {
  const ids = new Set(events.filter((e) => e.sessionUpdate === "tool_call").map((e) => e.toolCallId));
  const childrenOf = { __resolved: {} };
  const top = [];
  const turnCalls = new Map();
  let calls = 0;
  let truncated = false;
  events.forEach((e) => {
    if (e.streamItem) {
      if (e.streamItem === "attached") truncated = !!e.truncated;
      top.push(e);
      return;
    }
    if (e.sessionUpdate === "permission_resolved") {
      childrenOf.__resolved[e.requestId] = e;
      return;
    }
    if (!SV_RENDERED.has(e.sessionUpdate)) return;
    if (e.sessionUpdate === "user_message_chunk") calls = 0;
    if (e.sessionUpdate === "tool_call") calls++;
    if (e.sessionUpdate === "turn_ended") turnCalls.set(e, calls);
    const p = svParentOf(e);
    if (p && ids.has(p) && e.sessionUpdate !== "agent_thought_chunk") {
      (childrenOf[p] = childrenOf[p] || []).push(e);
    } else {
      top.push(e);
    }
  });
  const replayedTurns = top.filter((e) => e.replayed && e.sessionUpdate === "turn_ended").length;
  return { top, childrenOf, turnCalls, truncated, replayedTurns };
}

function SvTranscript() {
  const { scenario } = React.useContext(SvState);
  const lay = React.useMemo(() => svLayout(svEventsFor(scenario)), [scenario]);
  const ref = React.useRef(null);
  const [away, setAway] = React.useState(false);

  // A chat starts at the latest content; "just reloaded" starts at the top.
  React.useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const pin = () => {
      el.scrollTop = scenario === "replay" ? 0 : el.scrollHeight;
      setAway(false);
    };
    pin();
    // On first load the stylesheets and fonts settle after this effect, and
    // the heights change, so pin once more when they have.
    let live = true;
    const again = () => live && pin();
    const raf = requestAnimationFrame(again);
    const timer = setTimeout(again, 400);
    if (document.fonts && document.fonts.ready) document.fonts.ready.then(again);
    return () => {
      live = false;
      cancelAnimationFrame(raf);
      clearTimeout(timer);
    };
  }, [scenario]);
  const onScroll = (e) => {
    const el = e.currentTarget;
    setAway(el.scrollHeight - el.scrollTop - el.clientHeight > 80);
  };
  const toLatest = () => {
    const el = ref.current;
    if (el) el.scrollTo({ top: el.scrollHeight, behavior: "smooth" });
  };

  const nodes = [];
  if (lay.truncated) nodes.push(<SvTruncatedNotice key="truncated" />);
  lay.top.forEach((e, i) => {
    if (e.streamItem) {
      const key = `${e.streamItem}-${i}`;
      if (e.streamItem === "live" && lay.replayedTurns > 0) {
        nodes.push(<SvReplayDivider key={key} turns={lay.replayedTurns} />);
      } else if (e.streamItem === "session_started") {
        nodes.push(<SvRestartDivider key={key} />);
      }
      return;
    }
    const key = `${e.sessionUpdate}-${i}`;
    switch (e.sessionUpdate) {
      case "user_message_chunk": nodes.push(<SvUserMsg key={key} ev={e} />); break;
      case "agent_message_chunk": nodes.push(<SvAgentMsg key={key} ev={e} />); break;
      case "agent_thought_chunk": nodes.push(<SvThought key={key} ev={e} />); break;
      case "turn_ended": nodes.push(<SvTurnSep key={key} ev={e} calls={lay.turnCalls.get(e)} />); break;
      default: nodes.push(<SvItem key={key} ev={e} childrenOf={lay.childrenOf} />);
    }
  });

  return (
    <div className="sv-tr-wrap">
      <div className="sv-transcript" ref={ref} key={scenario} onScroll={onScroll}>
        <div className="sv-transcript-inner">{nodes}</div>
      </div>
      {away ? (
        <button type="button" className="sv-latest" onClick={toLatest}>
          ↓ latest
        </button>
      ) : null}
    </div>
  );
}

Object.assign(window, { SvTranscript, svLayout });
