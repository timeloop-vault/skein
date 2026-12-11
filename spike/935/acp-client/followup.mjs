// Follow-up spike (#935). Usage: node followup.mjs <1A|1B|2|3|3load|4> [sessionId]
import { spawn } from "node:child_process";
import { mkdirSync, writeFileSync, existsSync as _ex, createWriteStream } from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { Readable, Writable } from "node:stream";
import { client, ndJsonStream, methods, PROTOCOL_VERSION } from "@agentclientprotocol/sdk";
const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "..");
const SANDBOX = path.join(ROOT, "sandbox-followup");
mkdirSync(path.join(ROOT, "logs"), { recursive: true });
mkdirSync(SANDBOX, { recursive: true });
if (!_ex(path.join(SANDBOX, "a.txt"))) writeFileSync(path.join(SANDBOX, "a.txt"), "one\n");
if (!_ex(path.join(SANDBOX, "b.txt"))) writeFileSync(path.join(SANDBOX, "b.txt"), "two\n");
const tag = process.argv[2];
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
process.on("uncaughtException", (e) => console.log("uncaught", e?.message));
const log = createWriteStream(path.join(ROOT, "logs", `followup-${process.env.SPIKE_LOG ?? tag}.jsonl`), { flags: "a" });
const note = (o) => log.write(JSON.stringify({ t: new Date().toISOString(), dir: "note", ...o }) + "\n");
function tee(dir) { let buf = ""; return new TransformStream({ transform(c, ctl) { buf += Buffer.from(c).toString("utf8"); let i; while ((i = buf.indexOf("\n")) >= 0) { const l = buf.slice(0, i); buf = buf.slice(i + 1); if (l.trim()) log.write(JSON.stringify({ t: new Date().toISOString(), dir, line: l }) + "\n"); } ctl.enqueue(c); } }); }

const env = { ...process.env }; delete env.ANTHROPIC_API_KEY; delete env.GIT_DIR; delete env.GIT_WORK_TREE; delete env.GIT_INDEX_FILE;
const claudeAdapter = path.join(HERE, "node_modules/@agentclientprotocol/claude-agent-acp/dist/index.js");
const PLUGIN = process.env.SKEIN_PLUGIN_DIR; // path to a Claude Code plugin folder (item 2 only)
let caps = {}, cmd, args, shell = false, delay = 0, newMeta, hits = [], srv;
if (tag === "1A" || tag === "1B") { cmd = process.execPath; args = [claudeAdapter]; caps = tag === "1B" ? { subagents: {} } : {}; delay = 5000; }
else if (tag === "2") {
  if (!PLUGIN) { console.error("Item 2 needs SKEIN_PLUGIN_DIR: the path to a Claude Code plugin folder (the one containing .claude-plugin/)."); process.exit(2); }
  srv = http.createServer((rq, rs) => { let b = ""; rq.on("data", (d) => (b += d)); rq.on("end", () => { let keys; try { keys = Object.keys(JSON.parse(b)); } catch { keys = "nonjson"; } hits.push({ t: Date.now(), method: rq.method, url: rq.url, keys }); note({ hook: { method: rq.method, url: rq.url, keys } }); rs.statusCode = 200; rs.end("{}"); }); });
  await new Promise((r) => srv.listen(0, "127.0.0.1", r));
  env.SKEIN_REVIEW_URL = `http://127.0.0.1:${srv.address().port}/mcp`; env.SKEIN_REVIEW_TOKEN = "dummy-token"; env.SKEIN_HARNESS_ID = "dummy-harness"; env.SKEIN_ROOM_ID = "dummy-room";
  cmd = process.execPath; args = [claudeAdapter]; delay = 1000;
  newMeta = { claudeCode: { options: { plugins: [{ type: "local", path: PLUGIN }] } } };
} else if (tag.startsWith("3")) { cmd = "opencode"; args = ["acp"]; shell = true; }
else if (tag === "4") { cmd = "hermes"; args = ["acp"]; shell = true; }
const child = spawn(cmd, args, { stdio: ["pipe", "pipe", "pipe"], env, cwd: SANDBOX, shell });
child.on("error", (e) => console.log("spawn error", e.message));
child.stderr.pipe(createWriteStream(path.join(ROOT, "logs", `followup-${tag}-stderr.log`)));
const out = tee("c2a"); out.readable.pipeTo(Writable.toWeb(child.stdin));
const stream = ndJsonStream(out.writable, Readable.toWeb(child.stdout).pipeThrough(tee("a2c")));
const counts = {}, perms = [];
const app = client({ name: "acp-spike" })
  .onRequest(methods.client.session.requestPermission, async ({ params }) => {
    const opts = params.options ?? [];
    const rec = { sessionId: params.sessionId, toolCallId: params.toolCall?.toolCallId, meta: params._meta, tcMeta: params.toolCall?._meta, options: opts.map((o) => o.kind + ":" + o.name) };
    perms.push(rec); console.log("PERMISSION", JSON.stringify(rec)); note({ permissionAt: true });
    await sleep(delay);
    const pick = opts.find((o) => o.kind === "allow_once") ?? opts[0];
    return { outcome: pick ? { outcome: "selected", optionId: pick.optionId } : { outcome: "cancelled" } };
  })
  .onNotification(methods.client.session.update, async ({ params }) => {
    const u = params.update; counts[u.sessionUpdate] = (counts[u.sessionUpdate] ?? 0) + 1;
    if (u.sessionUpdate === "available_commands_update") console.log("COMMANDS", (u.availableCommands ?? []).map((c) => c.name).join(","));
    if (u.sessionUpdate === "subagent_update") note({ sub: u.state, at: "update" }), console.log("SUBAGENT_UPDATE", JSON.stringify(u).slice(0, 400));
  });
const conn = app.connect(stream); const cx = conn.agent; const req = (m, p) => cx.request(m, p);
async function turn(text) { const r = await Promise.race([req(methods.agent.session.prompt, { sessionId: sid, prompt: [{ type: "text", text }] }), sleep(240000).then(() => ({ stopReason: "CLIENT_TIMEOUT" }))]); console.log("stopReason", r.stopReason, JSON.stringify(r.usage ?? r._meta ?? "").slice(0, 200)); return r; }
let sid;
try {
  const init = await Promise.race([req(methods.agent.initialize, { protocolVersion: PROTOCOL_VERSION, clientCapabilities: caps, clientInfo: { name: "acp-spike", version: "0.0.1" } }), sleep(60000).then(() => { throw new Error("initialize timeout 60s"); })]);
  console.log("INIT", JSON.stringify({ pv: init.protocolVersion, agentInfo: init.agentInfo, capKeys: Object.keys(init.agentCapabilities ?? {}), auth: (init.authMethods ?? []).map((a) => a.id) }));
  if (tag !== "4") {
    if (tag === "3load") {
      sid = process.argv[3];
      const r = await req(methods.agent.session.load, { sessionId: sid, cwd: SANDBOX, mcpServers: [] }); console.log("LOAD ok", JSON.stringify(r).slice(0, 300)); await sleep(2500);
    } else {
      const ns = await req(methods.agent.session.new, { cwd: SANDBOX, mcpServers: [], ...(newMeta ? { _meta: newMeta } : {}) }); sid = ns.sessionId; console.log("SESSION", sid, JSON.stringify(ns).slice(0, 600));
      if (tag !== "3") { await req(methods.agent.session.setMode, { sessionId: sid, modeId: "default" }); await req(methods.agent.session.setConfigOption, { sessionId: sid, configId: "model", value: "haiku" }); }
      if (tag === "3" && process.env.SPIKE_OC_MODEL) { const r = await req(methods.agent.session.setConfigOption, { sessionId: sid, configId: "model", value: process.env.SPIKE_OC_MODEL }); console.log("SETMODEL", JSON.stringify(r).slice(0, 300)); }
      await sleep(1500);
      if (tag === "1A" || tag === "1B") await turn("Use a subagent (the Agent tool) to create the file sub.txt containing the word gamma. Do not create it yourself.");
      if (tag === "2") { await turn("Create p.txt containing the word epsilon."); await sleep(3000); }
      if (tag === "3") { await turn("Create o.txt containing the word delta."); await turn("Run `node --version` in the shell."); }
    }
  }
} catch (e) { console.log("FATAL", e.message, JSON.stringify(e.data ?? "")); }
if (tag === "1B") { for (let i = 0; i < 40; i++) { await sleep(1000); if (perms.length && i > 15) break; } }
console.log("COUNTS", JSON.stringify(counts)); console.log("PERMS", perms.length); if (srv) console.log("HOOKHITS", JSON.stringify(hits.map((h) => [h.url, h.keys])));
await sleep(500); child.kill(); if (srv) srv.close(); await sleep(300); log.end(); setTimeout(() => process.exit(0), 300);
