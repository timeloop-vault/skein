// App frame and mount. Step 2 extends this file.
//
// SvState (React context, on window) value:
//   { scenario, setScenario, mode, setMode, theme, setTheme }
//   scenario: "permission" | "running" | "idle" | "cancelled" | "replay"
//   mode:     "structured" | "terminal"
//   theme:    "dark" | "light"

const SvState = React.createContext(null);

const SV_SCENARIOS = [
  ["permission", "permission pending"],
  ["running", "running"],
  ["idle", "idle (end_turn)"],
  ["cancelled", "cancelled"],
  ["replay", "just reloaded"],
  ["slash", "slash completion"],
];

// "slash" shows the idle transcript. The data and the transcript call the
// global svEventsFor(scenario), so map it there once instead of editing them.
if (typeof window.svEventsFor === "function" && !window.svEventsFor.mapsSlash) {
  const baseEventsFor = window.svEventsFor;
  const mapped = (s) => baseEventsFor(s === "slash" ? "idle" : s);
  mapped.mapsSlash = true;
  window.svEventsFor = mapped;
}

function SvProtoBar() {
  const { scenario, setScenario, theme, setTheme, fakePending, setFakePending } = React.useContext(SvState);
  return (
    <div className="sv-protobar">
      <span className="sv-pb-label">prototype states</span>
      {SV_SCENARIOS.map(([id, label]) => (
        <button
          key={id}
          type="button"
          className={`sv-pb-btn${scenario === id ? " on" : ""}`}
          onClick={() => setScenario(id)}
        >
          {label}
        </button>
      ))}
      <span className="sv-pb-sep" />
      <button
        type="button"
        className={`sv-pb-btn${fakePending ? " on" : ""}`}
        title="Fakes a second pending request in the permission scenario"
        onClick={() => {
          setFakePending(!fakePending);
          if (!fakePending) setScenario("permission");
        }}
      >
        2 pending
      </button>
      <span className="sv-pb-sep" />
      <button type="button" className="sv-pb-btn" onClick={() => setTheme(theme === "dark" ? "light" : "dark")}>
        {theme === "dark" ? "light theme" : "dark theme"}
      </button>
    </div>
  );
}

function SvRoomStrip() {
  const { scenario } = React.useContext(SvState);
  const dot = scenario === "permission" ? "permission" : scenario === "running" ? "running" : "";
  return (
    <div className="sv-roomstrip">
      <div className="sv-room">
        <span className={`sv-dot ${dot}`} />
        <span>938 structured view</span>
        <span className="sv-room-branch">skein/938-structured-view-prototyp</span>
      </div>
    </div>
  );
}

function SvHarnessTabs() {
  const { mode } = React.useContext(SvState);
  return (
    <div className="sv-htabs">
      <div className="sv-htab active">
        <span className="sv-chip claude">C</span>
        <span>claude · CC-1</span>
        {mode === "structured" ? <span className="sv-tag">structured</span> : null}
      </div>
      <div className="sv-htab">
        <span className="sv-chip">sh</span>
        <span>shell</span>
      </div>
      <div className="sv-htab">
        <span className="sv-chip">f</span>
        <span>files</span>
      </div>
    </div>
  );
}

function SvView() {
  const { mode } = React.useContext(SvState);
  if (mode === "terminal") {
    return <SvTerminalView />;
  }
  return (
    <div className="sv-view">
      <SvHeader />
      <SvTranscript />
      <SvPermissionDock />
      <SvPromptBox />
    </div>
  );
}

function SvApp() {
  const [scenario, setScenario] = React.useState("permission");
  const [mode, setMode] = React.useState("structured");
  const [theme, setTheme] = React.useState("dark");
  const [acpMode, setAcpMode] = React.useState(window.SV_MODES?.current || "default");
  const [modelId, setModelId] = React.useState(window.SV_MODELS?.current || "");
  const [fakePending, setFakePending] = React.useState(false);
  const value = {
    scenario, setScenario, mode, setMode, theme, setTheme,
    acpMode, setAcpMode, modelId, setModelId, fakePending, setFakePending,
  };
  return (
    <SvState.Provider value={value}>
      <div className={`sv-page ${theme === "dark" ? "sk-dark" : "sk-light"}`}>
        <SvProtoBar />
        <div className="sv-app">
          <SvRoomStrip />
          <div className="sv-workspace">
            <div className="sv-col">
              <SvHarnessTabs />
              <SvView />
            </div>
            <SvLiveContext />
          </div>
        </div>
      </div>
    </SvState.Provider>
  );
}

Object.assign(window, { SvState, SvApp });
ReactDOM.createRoot(document.getElementById("root")).render(<SvApp />);
