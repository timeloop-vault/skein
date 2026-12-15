// Shared helpers for the step 2 controls (header, permission dock, prompt box,
// terminal mode). The components themselves live in sv-header.jsx,
// sv-permission.jsx, sv-prompt.jsx and sv-terminal.jsx. Read state with
// React.useContext(SvState); the context also carries the session state the
// controls share: acpMode / setAcpMode, modelId / setModelId, and the
// prototype toggle fakePending / setFakePending.

const SV_SESSION_ID = "4220cbc1";

function svModeLabel(id) {
  const list = window.SV_MODES?.available || [];
  return list.find((m) => m.id === id)?.label || id || "";
}

function svModelName(id) {
  const list = window.SV_MODELS?.available || [];
  return list.find((m) => m.modelId === id)?.name || id || "";
}

// A trigger plus a popover that closes on outside click and Esc.
// render({ open, toggle }) draws the trigger; children is a node or a
// function (close) => node.
function SvMenu({ render, children, align = "left", className = "" }) {
  const [open, setOpen] = React.useState(false);
  const ref = React.useRef(null);
  React.useEffect(() => {
    if (!open) return undefined;
    const onDown = (e) => {
      if (ref.current && !ref.current.contains(e.target)) setOpen(false);
    };
    const onKey = (e) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);
  const close = () => setOpen(false);
  return (
    <span className="sv-menu" ref={ref}>
      {render({ open, toggle: () => setOpen((o) => !o) })}
      {open ? (
        <div className={`sv-pop ${align === "right" ? "right" : "left"} ${className}`}>
          {typeof children === "function" ? children(close) : children}
        </div>
      ) : null}
    </span>
  );
}

// The confirm popover body used by both mode switches.
function SvConfirm({ title, body, warn, confirmLabel, onConfirm, close }) {
  return (
    <div className="sv-confirm">
      <div className="sv-confirm-title">{title}</div>
      <div className="sv-confirm-body">{body}</div>
      {warn ? <div className="sv-confirm-warn">{warn}</div> : null}
      <div className="sv-confirm-btns">
        <button
          type="button"
          className="sv-btn primary"
          onClick={() => {
            close();
            onConfirm();
          }}
        >
          {confirmLabel}
        </button>
        <button type="button" className="sv-btn" onClick={close}>
          Stay here
        </button>
      </div>
    </div>
  );
}

Object.assign(window, { SV_SESSION_ID, svModeLabel, svModelName, SvMenu, SvConfirm });
