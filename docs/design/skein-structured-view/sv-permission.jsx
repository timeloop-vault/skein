// The pending permission request, pinned between transcript and prompt box.
// Buttons come from the request's `options`, in order, styled by `kind` only.

// Render `backticked` parts of an option name in mono.
function svOptionLabel(name) {
  return String(name || "")
    .split(/(`[^`]*`)/)
    .map((part, i) =>
      part.length > 1 && part.startsWith("`") && part.endsWith("`") ? (
        <code key={i} className="sv-opt-code">{part.slice(1, -1)}</code>
      ) : (
        <React.Fragment key={i}>{part}</React.Fragment>
      ),
    );
}

function svKindClass(kind) {
  if (kind === "allow_once") return "allow-once";
  if (kind === "allow_always") return "allow-always";
  if (kind === "reject_once" || kind === "reject_always") return "reject";
  return "other";
}

function SvPermissionBody({ req }) {
  const tc = req.toolCall || {};
  const items = tc.content || [];
  if (tc.kind === "execute") {
    const cmd = tc.rawInput?.command || tc.title || "";
    const note = items.find((c) => c.type === "content")?.text;
    return (
      <>
        <pre className="sv-perm-cmd"><span className="sv-perm-prompt">$</span> {cmd}</pre>
        {note ? <div className="sv-perm-note">{note}</div> : null}
      </>
    );
  }
  const diff = items.find((c) => c.type === "diff");
  if (tc.kind === "edit" && diff) {
    return (
      <div className="sv-perm-diff">
        <SvDiff path={diff.path} oldText={diff.oldText} newText={diff.newText} startLine={diff.startLine} />
      </div>
    );
  }
  const text = items.map((c) => c.text).filter(Boolean).join("\n");
  return <SvPreview label={tc.title || req.toolName || "request"} text={text} />;
}

function SvPermissionCard({ queue, onAnswered }) {
  const [idx, setIdx] = React.useState(0);
  const [chosen, setChosen] = React.useState(null); // { requestId, optionId }
  const timer = React.useRef(null);
  const [waited, setWaited] = React.useState(42);
  const req = queue[Math.min(idx, queue.length - 1)];
  const options = req?.options || [];
  const locked = chosen !== null;

  React.useEffect(() => () => clearTimeout(timer.current), []);
  React.useEffect(() => {
    const id = setInterval(() => setWaited((w) => w + 1), 1000);
    return () => clearInterval(id);
  }, []);

  const answer = (opt) => {
    if (locked) return;
    setChosen({ requestId: req.requestId, optionId: opt.optionId, name: opt.name });
    timer.current = setTimeout(() => {
      setChosen(null);
      onAnswered(req.requestId);
    }, 1100);
  };

  // Number keys answer, unless the user is typing somewhere.
  React.useEffect(() => {
    const onKey = (e) => {
      const t = e.target;
      if (t && (t.tagName === "TEXTAREA" || t.tagName === "INPUT")) return;
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      const n = Number.parseInt(e.key, 10);
      if (n >= 1 && n <= options.length) answer(options[n - 1]);
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  });

  if (!req) return null;
  const many = queue.length > 1;
  return (
    <div className="sv-perm" key={req.requestId}>
      <div className="sv-perm-head">
        <span className="sv-perm-glyph">!</span>
        <span className="sv-perm-label">permission</span>
        {many ? (
          <span className="sv-perm-queue">
            {Math.min(idx, queue.length - 1) + 1} of {queue.length}
          </span>
        ) : null}
        <span className="sv-perm-title">{req.title}</span>
        <span className="sv-perm-who">
          {req.agentType ? <span className="sv-pill sv-perm-agent">{req.agentType}</span> : <span>main session</span>}
        </span>
        <span className="sv-perm-wait">waiting {Math.floor(waited / 60)}:{String(waited % 60).padStart(2, "0")}</span>
        {many ? (
          <button
            type="button"
            className="sv-perm-next"
            disabled={locked}
            onClick={() => setIdx((idx + 1) % queue.length)}
          >
            next
          </button>
        ) : null}
      </div>
      <SvPermissionBody req={req} />
      <div className="sv-perm-opts">
        {options.map((opt, i) => {
          const mine = locked && chosen.optionId === opt.optionId;
          return (
            <button
              key={opt.optionId}
              type="button"
              disabled={locked}
              className={`sv-opt ${svKindClass(opt.kind)}${mine ? " chosen" : ""}${locked && !mine ? " dim" : ""}`}
              onClick={() => answer(opt)}
            >
              <span className="sv-opt-key">{i + 1}</span>
              <span>{svOptionLabel(opt.name)}</span>
            </button>
          );
        })}
      </div>
      {locked ? <div className="sv-perm-foot answered">answered · {chosen.name}</div> : null}
    </div>
  );
}

function SvPermissionDock() {
  const { scenario, setScenario, fakePending, setFakePending } = React.useContext(SvState);
  if (scenario !== "permission") return null;
  const all = window.SV_PERMISSIONS || [];
  const pending = all.filter((p) => !p.answeredOptionId);
  // Prototype toggle: fake a second pending request from the answered sample.
  const answered = all.find((p) => p.answeredOptionId);
  const queue =
    fakePending && answered ? [...pending, { ...answered, requestId: `${answered.requestId}-2`, answeredOptionId: null }] : pending;
  const onEmpty = () => {
    setFakePending(false);
    setScenario("running");
  };
  return <SvPermissionQueue key={`${fakePending}`} initial={queue} onEmpty={onEmpty} />;
}

function SvPermissionQueue({ initial, onEmpty }) {
  const [gone, setGone] = React.useState([]);
  const queue = initial.filter((p) => !gone.includes(p.requestId));
  if (queue.length === 0) return null;
  return (
    <SvPermissionCard
      queue={queue}
      onAnswered={(id) => {
        if (queue.length <= 1) onEmpty();
        else setGone((g) => [...g, id]);
      }}
    />
  );
}

Object.assign(window, { SvPermissionDock });
