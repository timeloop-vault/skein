// Tool-call content blocks: the unified diff (drawn like the Review pane)
// and the terminal / output preview (drawn like Live Context's
// ResultPreview).

function svDiffOps(oldText, newText) {
  const a = oldText ? oldText.split("\n") : [];
  const b = newText ? newText.split("\n") : [];
  const n = a.length;
  const m = b.length;
  const dp = Array.from({ length: n + 1 }, () => new Uint16Array(m + 1));
  for (let i = n - 1; i >= 0; i--) {
    for (let j = m - 1; j >= 0; j--) {
      dp[i][j] = a[i] === b[j] ? dp[i + 1][j + 1] + 1 : Math.max(dp[i + 1][j], dp[i][j + 1]);
    }
  }
  const ops = [];
  let i = 0;
  let j = 0;
  while (i < n || j < m) {
    if (i < n && j < m && a[i] === b[j]) { ops.push({ t: "ctx", text: a[i], o: i, n: j }); i++; j++; }
    else if (j < m && (i >= n || dp[i][j + 1] >= dp[i + 1][j])) { ops.push({ t: "add", text: b[j], n: j }); j++; }
    else { ops.push({ t: "del", text: a[i], o: i }); i++; }
  }
  return ops;
}

// Group ops into hunks with `ctx` lines of context around each change.
function svHunks(ops, ctx = 3) {
  const keep = new Array(ops.length).fill(false);
  ops.forEach((op, k) => {
    if (op.t === "ctx") return;
    for (let x = Math.max(0, k - ctx); x <= Math.min(ops.length - 1, k + ctx); x++) keep[x] = true;
  });
  const hunks = [];
  let cur = null;
  ops.forEach((op, k) => {
    if (!keep[k]) { cur = null; return; }
    if (!cur) { cur = []; hunks.push(cur); }
    cur.push(op);
  });
  return hunks;
}

function svDiffStats(content) {
  let add = 0;
  let del = 0;
  (content || []).forEach((c) => {
    if (c.type !== "diff") return;
    svDiffOps(c.oldText, c.newText).forEach((op) => {
      if (op.t === "add") add++;
      else if (op.t === "del") del++;
    });
  });
  return { add, del };
}

function SvDiff({ path, oldText, newText, startLine }) {
  const base = startLine || 1;
  const hunks = svHunks(svDiffOps(oldText, newText));
  const { add, del } = svDiffStats([{ type: "diff", oldText, newText }]);
  return (
    <div className="sv-diff">
      <div className="sv-diffhead">
        <span className="sv-diffpath">{path}</span>
        <span className="sv-delta-add">+{add}</span>
        <span className="sv-delta-del">−{del}</span>
      </div>
      <div className="sv-diffbody">
        {hunks.map((h, hi) => {
          const first = h[0];
          const from = base + (first.o !== undefined ? first.o : first.n);
          return (
            <div key={hi}>
              <div className="sv-hunksep">line {from}</div>
              {h.map((op, k) => (
                <div key={k} className={`sv-dl ${op.t === "add" ? "add" : op.t === "del" ? "del" : ""}`}>
                  <span className="sv-gutter">
                    <span className="sv-ln">{op.o !== undefined ? base + op.o : ""}</span>
                    <span className="sv-ln">{op.n !== undefined ? base + op.n : ""}</span>
                  </span>
                  <span className="sv-marker">{op.t === "add" ? "+" : op.t === "del" ? "−" : " "}</span>
                  <span className="sv-src">{op.text || " "}</span>
                </div>
              ))}
            </div>
          );
        })}
      </div>
    </div>
  );
}

function SvPreview({ label, text, exit }) {
  const [tall, setTall] = React.useState(false);
  const lines = text ? text.split("\n").length : 0;
  return (
    <div className={`sv-preview${tall ? " tall" : ""}`}>
      <div className="sv-phead">
        <span>{label}</span>
        {exit !== undefined && exit !== null ? (
          <span className={`sv-exit ${exit === 0 ? "ok" : "err"}`}>exit {exit}</span>
        ) : null}
        <span className="sv-psize">{lines} {lines === 1 ? "line" : "lines"}</span>
        {lines > 3 ? (
          <button type="button" className="sv-expand" onClick={() => setTall(!tall)}>
            {tall ? "collapse" : "expand"}
          </button>
        ) : null}
      </div>
      <pre className="sv-pbody">{text}</pre>
    </div>
  );
}

Object.assign(window, { SvDiff, SvPreview, svDiffStats });
