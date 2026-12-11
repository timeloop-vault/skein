import { readFileSync } from "node:fs";
const [f, ...pats] = process.argv.slice(2);
for (const l of readFileSync(f, "utf8").split("\n").filter(Boolean)) { const r = JSON.parse(l); if (pats.some((p) => new RegExp(p).test(r.line))) console.log(r.t.slice(11, 23), r.dir, r.line.slice(0, +process.env.W || 600)); }
