// Summarise a protocol log: node analyze.mjs <file.jsonl>...
import { readFileSync } from "node:fs";
const tally = {};
for (const f of process.argv.slice(2)) for (const l of readFileSync(f, "utf8").split("\n").filter(Boolean)) {
  const { dir, line } = JSON.parse(l); let m; try { m = JSON.parse(line); } catch { continue; }
  let k = m.method ?? (m.result !== undefined || m.error ? "<response>" : "?");
  if (m.method === "session/update") { const u = m.params.update; k += " " + u.sessionUpdate; if (u.kind) k += " kind=" + u.kind; const c = (u.content ?? []).map?.((x) => x.type).filter(Boolean); if (c?.length) k += " content=" + [...new Set(c)]; }
  k = dir + " " + k; tally[k] = (tally[k] ?? 0) + 1;
}
for (const [k, v] of Object.entries(tally).sort()) console.log(v, k);
