// Live Context stub for the right pane: a real-looking Plan card fed by the
// latest `plan` update visible in the current scenario, and an Activity card.

function SvPlanCard() {
  const { scenario } = React.useContext(SvState);
  const plans = svEventsFor(scenario).filter((e) => e.sessionUpdate === "plan");
  const plan = plans.length ? plans[plans.length - 1] : null;
  const done = plan ? plan.entries.filter((e) => e.status === "completed").length : 0;
  return (
    <div className="sv-card">
      <div className="sv-card-head">
        <span className="sv-card-label">Plan</span>
        {plan ? <span className="sv-card-meta">{done}/{plan.entries.length}</span> : null}
      </div>
      {plan ? (
        <div className="sv-plan">
          <div className="sv-plan-group">
            <div className="sv-plan-grouphead">
              <span>claude · CC-1</span>
              <span className="count">{done}/{plan.entries.length}</span>
            </div>
            {plan.entries.map((e, i) => (
              <div
                key={i}
                className={`sv-plan-row ${e.status === "completed" ? "done" : e.status === "in_progress" ? "now" : "next"}`}
              >
                <span className="box" />
                <span className="text">{e.content}</span>
                {e.priority === "high" ? <span className="pri high">high</span> : null}
              </div>
            ))}
          </div>
        </div>
      ) : (
        <div className="sv-card-empty">No plan yet</div>
      )}
    </div>
  );
}

function SvActivityCard() {
  const { scenario } = React.useContext(SvState);
  const calls = svEventsFor(scenario)
    .filter((e) => e.sessionUpdate === "tool_call" && !e.parentToolCallId && e.status === "completed")
    .slice(-4);
  return (
    <div className="sv-card grow">
      <div className="sv-card-head">
        <span className="sv-card-label">Activity</span>
      </div>
      <div className="sv-lc-rows">
        {calls.map((e) => (
          <SvToolRowCompact key={e.toolCallId} ev={e} />
        ))}
      </div>
      <div className="sv-card-dim">one row renderer, two places</div>
    </div>
  );
}

function SvLiveContext() {
  return (
    <div className="sv-lc">
      <div className="sv-lc-tabs">
        <span className="on">Live Context</span>
        <span>Review</span>
      </div>
      <SvPlanCard />
      <SvActivityCard />
    </div>
  );
}

Object.assign(window, { SvLiveContext, SvPlanCard });
