// Terminal mode: a slim bar and a faux resumed Claude Code TUI. Static.

// The tail of the sample session, read from the same data the structured
// view renders, so both views show one conversation.
function svTermTail() {
  const ev = window.svEventsFor("idle");
  const top = (e) => !e.parentToolCallId;
  const users = ev.filter((e) => e.sessionUpdate === "user_message_chunk");
  const prompt = users[users.length - 1]?.content.text || "";
  const calls = ev.filter((e) => e.sessionUpdate === "tool_call" && top(e));
  const picks = [calls.find((c) => c.kind === "read" && c.locations[0]?.line), calls.find((c) => c.kind === "edit"), calls.find((c) => c.kind === "execute")].filter(Boolean);
  const agents = ev.filter((e) => e.sessionUpdate === "agent_message_chunk" && top(e));
  const finalText = agents[agents.length - 1]?.content.text || "";
  const first = finalText.split("\n").find((l) => l.trim() && !l.startsWith("#")) || "";
  return { prompt, picks, first };
}

function svToolLine(c) {
  const name = c._meta?.claudeCode?.toolName || c.kind;
  const arg = c.title.startsWith(`${name} `) ? c.title.slice(name.length + 1) : c.title;
  let result = "";
  if (c.derived?.lines) result = `Read ${c.derived.lines} lines`;
  else if (c.derived?.matches) result = `Found ${c.derived.matches} matches`;
  else if (c.content[0]?.type === "diff") result = "Updated the file";
  else if (c.content[0]?.type === "terminal") {
    const out = c.content[0].output.split("\n").filter((l) => l.startsWith("test result"));
    result = out[0] || "exit " + c.content[0].exitCode;
  }
  return { name, arg, result };
}

function SvFauxTerminal() {
  const { modelId } = React.useContext(SvState);
  const { prompt, picks, first } = svTermTail();
  const usage = window.SV_USAGE;
  const pct = Math.round((usage.used / usage.size) * 100);
  return (
    <div className="sv-faux">
      <div>
        <span className="t-accent">✻</span> <b>Claude Code</b> <span className="t-dim">resumed session {SV_SESSION_ID}</span>
      </div>
      <div className="t-dim">  cwd: …/skein-wt/938-structured-view-prototyp</div>
      <div className="t-gap" />
      <div className="t-hang">
        <span className="t-dim">&gt;</span> {prompt}
      </div>
      {picks.map((c) => {
        const l = svToolLine(c);
        return (
          <div key={c.toolCallId} className="t-blk">
            <div>
              <span className="t-ok">●</span> <b>{l.name}</b>
              <span className="t-dim">({l.arg})</span>
            </div>
            <div className="t-dim t-hang">{"  ⎿  "}{l.result}</div>
          </div>
        );
      })}
      <div className="t-blk t-hang">
        <span className="t-ok">●</span> {first}
      </div>
      <div className="t-gap" />
      <div className="sv-faux-box">
        <span className="t-dim">&gt;</span> <span className="t-caret" />
      </div>
      <div className="sv-faux-status t-dim">
        <span>  ? for shortcuts</span>
        <span>{svModelName(modelId)} · {pct}% context</span>
      </div>
    </div>
  );
}

function SvTerminalView() {
  const { setMode } = React.useContext(SvState);
  return (
    <div className="sv-view sv-termview">
      <div className="sv-hbar">
        <span className="sv-tag">terminal</span>
        <span className="sv-sid">{SV_SESSION_ID}</span>
        <span className="sv-dim3">same conversation</span>
        <span className="sv-grow" />
        <SvMenu
          align="right"
          render={({ open, toggle }) => (
            <button type="button" className={`sv-hbtn${open ? " open" : ""}`} onClick={toggle}>
              <span>Back to structured view</span>
            </button>
          )}
        >
          {(close) => (
            <SvConfirm
              title="Back to the structured view?"
              body="Restarts claude · CC-1 in structured mode on the same session. History is replayed into the view."
              confirmLabel="Back to structured view"
              onConfirm={() => setMode("structured")}
              close={close}
            />
          )}
        </SvMenu>
      </div>
      <div className="sv-term">
        <SvFauxTerminal />
      </div>
    </div>
  );
}

Object.assign(window, { SvTerminalView });
