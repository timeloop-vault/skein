// The prompt box: multiline input, slash completion, send and cancel.

const SV_SLASH_PREFILL = "/co";

// Prefix matches first, then substring matches. Each result keeps the
// index and length of the typed part so it can be drawn bold.
function svSlashMatches(text) {
  const q = text.slice(1).toLowerCase();
  const cmds = window.SV_COMMANDS || [];
  const pre = [];
  const sub = [];
  cmds.forEach((c) => {
    const at = c.name.toLowerCase().indexOf(q);
    if (at === 0) pre.push({ c, at, len: q.length });
    else if (at > 0) sub.push({ c, at, len: q.length });
  });
  return [...pre, ...sub];
}

function SvSlashName({ name, at, len }) {
  return (
    <span className="sv-sl-name">
      /{name.slice(0, at)}
      <b>{name.slice(at, at + len)}</b>
      {name.slice(at + len)}
    </span>
  );
}

function SvSlashPopup({ matches, active, onPick, itemRefs }) {
  return (
    <div className="sv-slash">
      <div className="sv-slash-head">commands · from available_commands_update · {matches.length}</div>
      {matches.length === 0 ? (
        <div className="sv-slash-empty">no command matches</div>
      ) : (
        <div className="sv-slash-list">
          {matches.map((m, i) => (
            <div
              key={m.c.name}
              ref={(el) => {
                itemRefs.current[i] = el;
              }}
              className={`sv-sl${i === active ? " on" : ""}`}
              onMouseDown={(e) => {
                e.preventDefault();
                onPick(m.c);
              }}
            >
              <SvSlashName name={m.c.name} at={m.at} len={m.len} />
              <span className="sv-sl-desc">{m.c.description}</span>
              {m.c.input?.hint ? <span className="sv-sl-hint">{m.c.input.hint}</span> : null}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

function SvPromptBox() {
  const { scenario, setScenario, acpMode, modelId } = React.useContext(SvState);
  const [text, setText] = React.useState(scenario === "slash" ? SV_SLASH_PREFILL : "");
  const [popClosed, setPopClosed] = React.useState(false);
  const [active, setActive] = React.useState(0);
  const [noticeGone, setNoticeGone] = React.useState(false);
  // Type and hold: Enter during a turn keeps the text in the box, read-only,
  // and the view sends it when the turn ends (the daemon refuses mid-turn).
  const [held, setHeld] = React.useState(false);
  const [keptDraft, setKeptDraft] = React.useState(false);
  const [sentNote, setSentNote] = React.useState(false);
  const area = React.useRef(null);
  const itemRefs = React.useRef([]);
  const prev = React.useRef(scenario);

  React.useEffect(() => {
    if (prev.current !== scenario) {
      if (held && scenario === "idle") {
        setText("");
        setSentNote(true);
      }
      if (held && scenario === "cancelled") setKeptDraft(true);
      else setKeptDraft(false);
      if (held && scenario !== "running" && scenario !== "permission") setHeld(false);
      if (scenario === "slash") {
        setText(SV_SLASH_PREFILL);
        setPopClosed(false);
      } else if (prev.current === "slash") {
        setText("");
      }
      setNoticeGone(false);
      prev.current = scenario;
    }
  }, [scenario]);

  React.useEffect(() => {
    if (!sentNote) return undefined;
    const id = setTimeout(() => setSentNote(false), 4000);
    return () => clearTimeout(id);
  }, [sentNote]);

  // Auto-grow from 1 to 8 lines.
  React.useLayoutEffect(() => {
    const el = area.current;
    if (!el) return;
    el.style.height = "auto";
    // Never below one row: a 0 scrollHeight (measured while hidden) must not collapse it.
    el.style.height = `${Math.max(19, Math.min(el.scrollHeight, 8 * 19 + 2))}px`;
  }, [text]);

  const busy = scenario === "running" || scenario === "permission";
  const slashOn = !held && text.startsWith("/") && !/\s/.test(text);
  const matches = slashOn ? svSlashMatches(text) : [];
  const popOpen = slashOn && !popClosed;
  const sel = Math.min(active, Math.max(matches.length - 1, 0));

  React.useEffect(() => {
    itemRefs.current[sel]?.scrollIntoView?.({ block: "nearest" });
  }, [sel, popOpen]);

  const change = (v) => {
    setText(v);
    setPopClosed(false);
    setActive(0);
  };
  const pick = (c) => {
    change(`/${c.name} `);
    area.current?.focus();
  };
  const send = () => {
    if (!text.trim() || held) return;
    if (busy) {
      setHeld(true);
      return;
    }
    setText("");
    setScenario("running");
  };
  const cancel = () => setScenario("cancelled");
  const unqueue = () => {
    setHeld(false);
    area.current?.focus();
  };

  const onKeyDown = (e) => {
    if (popOpen) {
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        const n = matches.length || 1;
        setActive((sel + (e.key === "ArrowDown" ? 1 : n - 1)) % n);
        return;
      }
      if ((e.key === "Enter" || e.key === "Tab") && !e.shiftKey && matches[sel]) {
        e.preventDefault();
        pick(matches[sel].c);
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        setPopClosed(true);
        return;
      }
    }
    if (e.key === "Escape" && busy) {
      e.preventDefault();
      cancel();
      return;
    }
    if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
      e.preventDefault();
      send();
    }
  };

  const placeholder = busy
    ? "Type the next message"
    : "Message claude · / for commands";

  return (
    <div className="sv-pwrap">
      {scenario === "cancelled" && !noticeGone ? (
        <div className="sv-notice">
          <span>
            Turn cancelled (stopReason: cancelled)
            {keptDraft ? " · queued message kept as a draft" : ""}
          </span>
          <button type="button" className="sv-x" onClick={() => setNoticeGone(true)} title="Dismiss">
            ×
          </button>
        </div>
      ) : null}
      {sentNote ? (
        <div className="sv-notice ok">
          <span>queued message sent</span>
        </div>
      ) : null}
      <div className="sv-pbox">
        {popOpen ? <SvSlashPopup matches={matches} active={sel} onPick={pick} itemRefs={itemRefs} /> : null}
        <div className="sv-pin">
          <textarea
            ref={area}
            className="sv-ta"
            rows={1}
            value={text}
            placeholder={placeholder}
            onChange={(e) => change(e.target.value)}
            onKeyDown={onKeyDown}
            readOnly={held}
            spellCheck={false}
          />
          {held ? (
            <>
              <span className="sv-queued">queued</span>
              <button type="button" className="sv-qx" onClick={unqueue} title="unqueue">
                ×
              </button>
            </>
          ) : null}
        </div>
        <div className="sv-pfoot">
          <span className="sv-pstate">
            {svModeLabel(acpMode)} · {svModelName(modelId)}
          </span>
          <span className="sv-grow" />
          {scenario === "permission" ? (
            <span className="sv-phint perm">waiting on the permission above</span>
          ) : null}
          <span className="sv-phint">
            {held
              ? "queued · sends when the turn ends"
              : busy
                ? "Enter queue · Esc cancel turn"
                : "Enter send · Shift+Enter newline"}
          </span>
          {busy ? (
            <button type="button" className="sv-send cancel" onClick={cancel}>
              <span className="sv-stop">■</span> Cancel
            </button>
          ) : (
            <button type="button" className="sv-send" onClick={send}>
              Send
            </button>
          )}
        </div>
      </div>
    </div>
  );
}

Object.assign(window, { SvPromptBox });
