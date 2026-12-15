// The 32px bar above the transcript: tags, session id, mode and model
// pickers, context meter, and the switch to terminal mode.

function SvPicker({ label, warn, items, currentId, onPick, title }) {
  return (
    <SvMenu
      render={({ open, toggle }) => (
        <button
          type="button"
          className={`sv-hbtn${open ? " open" : ""}${warn ? " warn" : ""}`}
          onClick={toggle}
          title={title}
        >
          <span>{label}</span>
          <span className="sv-hcaret">▾</span>
        </button>
      )}
    >
      {(close) => (
        <div className="sv-list">
          {items.map((it) => (
            <button
              key={it.id}
              type="button"
              className={`sv-li${it.id === currentId ? " cur" : ""}`}
              onClick={() => {
                onPick(it.id);
                close();
              }}
            >
              <span className="sv-li-mark">{it.id === currentId ? "●" : ""}</span>
              <span className="sv-li-main">
                <span className={`sv-li-name${it.warn ? " warn" : ""}`}>{it.name}</span>
                <span className="sv-li-desc">{it.description}</span>
              </span>
            </button>
          ))}
        </div>
      )}
    </SvMenu>
  );
}

function svFmtK(n) {
  return n >= 1000 ? `${Math.round(n / 1000)}k` : String(n);
}

function SvContextMeter() {
  const usage = window.SV_USAGE;
  if (!usage || !usage.size) return null;
  const pct = Math.round((usage.used / usage.size) * 100);
  const level = pct >= 90 ? "err" : pct >= 70 ? "warn" : "";
  return (
    <SvMenu
      align="right"
      render={({ open, toggle }) => (
        <button type="button" className={`sv-meter${open ? " open" : ""}`} onClick={toggle} title="Context">
          <span className="sv-meter-bar">
            <span className={`sv-meter-fill ${level}`} style={{ width: `${Math.min(pct, 100)}%` }} />
          </span>
          <span className="sv-meter-text">
            {svFmtK(usage.used)} / {svFmtK(usage.size)} · {pct}%
          </span>
        </button>
      )}
    >
      <div className="sv-kv">
        <div className="sv-kv-title">context</div>
        <div className="sv-kv-row"><span>used</span><span>{usage.used.toLocaleString("en-US")} tokens</span></div>
        <div className="sv-kv-row"><span>size</span><span>{usage.size.toLocaleString("en-US")} tokens</span></div>
        <div className="sv-kv-row"><span>percent</span><span>{pct}%</span></div>
        <div className="sv-kv-foot">from usage_update</div>
      </div>
    </SvMenu>
  );
}

function SvHeader() {
  const { scenario, setMode, acpMode, setAcpMode, modelId, setModelId } = React.useContext(SvState);
  const turnRunning = scenario === "permission" || scenario === "running";
  const modes = (window.SV_MODES?.available || []).map((m) => ({
    id: m.id,
    name: m.label,
    description: m.description,
    warn: m.id === "bypassPermissions",
  }));
  const models = (window.SV_MODELS?.available || []).map((m) => ({
    id: m.modelId,
    name: m.name,
    description: m.description,
  }));
  return (
    <div className="sv-hbar">
      <span className="sv-tag">structured</span>
      <span className="sv-tag dim">experimental</span>
      <span className="sv-sid">{SV_SESSION_ID}</span>
      <span className="sv-hsep" />
      <SvPicker
        label={svModeLabel(acpMode)}
        warn={acpMode === "bypassPermissions"}
        items={modes}
        currentId={acpMode}
        onPick={setAcpMode}
        title="Permission mode (session/set_mode)"
      />
      <SvPicker
        label={svModelName(modelId)}
        items={models}
        currentId={modelId}
        onPick={setModelId}
        title="Model"
      />
      <SvContextMeter />
      <span className="sv-grow" />
      <SvMenu
        align="right"
        render={({ open, toggle }) => (
          <button type="button" className={`sv-hbtn${open ? " open" : ""}`} onClick={toggle}>
            <span className="sv-glyph">&gt;_</span>
            <span>Open in terminal</span>
          </button>
        )}
      >
        {(close) => (
          <SvConfirm
            title="Open this conversation in the terminal?"
            body="Restarts claude · CC-1 as a terminal harness on the same session. The structured view closes; switch back any time. One mode at a time."
            warn={turnRunning ? "A turn is running. Switching interrupts it." : null}
            confirmLabel="Open in terminal"
            onConfirm={() => setMode("terminal")}
            close={close}
          />
        )}
      </SvMenu>
    </div>
  );
}

Object.assign(window, { SvHeader });
