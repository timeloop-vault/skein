// Standalone ACP client spike (#935). Usage: node client.mjs <probe|run|reopen> [sessionId]
// Capabilities advertised: none (no fs, no terminal) -> the adapter uses its own built-in tools.
import { spawn } from "node:child_process";
import { mkdirSync, writeFileSync, existsSync as _ex, createWriteStream } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { Readable, Writable } from "node:stream";
import { client, ndJsonStream, methods, PROTOCOL_VERSION } from "@agentclientprotocol/sdk";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "..");
const LOGS = path.join(ROOT, "logs");
const SANDBOX = path.join(ROOT, "sandbox-repo");
mkdirSync(LOGS, { recursive: true });
mkdirSync(SANDBOX, { recursive: true });
if (!_ex(path.join(SANDBOX, "readme.txt"))) writeFileSync(path.join(SANDBOX, "readme.txt"), "hello world\nsecond line\n");
const mode = process.argv[2] ?? "probe";
process.on("uncaughtException", (e) => { if (e?.code !== "ABORT_ERR") console.log("uncaught", e?.message); });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---- logging: every raw line, both directions, to logs/<scenario>.jsonl (+ all-<mode>.jsonl)
const files = {};
const sink = (name) => (files[name] ??= createWriteStream(path.join(LOGS, name + ".jsonl"), { flags: "a" }));
let scenario = mode;
function logLine(dir, line) {
  if (!line.trim()) return;
  const rec = JSON.stringify({ t: new Date().toISOString(), dir, line }) + "\n";
  sink(scenario).write(rec); sink("all-" + mode).write(rec);
}
function tee(dir) { // pass-through TransformStream that logs complete lines verbatim
  let buf = "";
  return new TransformStream({
    transform(chunk, ctl) {
      buf += Buffer.from(chunk).toString("utf8");
      let i; while ((i = buf.indexOf("\n")) >= 0) { logLine(dir, buf.slice(0, i)); buf = buf.slice(i + 1); }
      ctl.enqueue(chunk);
    },
  });
}

// ---- spawn adapter
const adapter = path.join(HERE, "node_modules/@agentclientprotocol/claude-agent-acp/dist/index.js");
const env = { ...process.env }; delete env.ANTHROPIC_API_KEY; delete env.GIT_DIR; delete env.GIT_WORK_TREE; delete env.GIT_INDEX_FILE;
const child = spawn(process.execPath, [adapter], { stdio: ["pipe", "pipe", "pipe"], env, cwd: SANDBOX });
console.log("adapter pid", child.pid);
child.stderr.pipe(createWriteStream(path.join(LOGS, `adapter-stderr-${mode}.log`)));
const outTee = tee("c2a"); outTee.readable.pipeTo(Writable.toWeb(child.stdin));
const stream = ndJsonStream(outTee.writable, Readable.toWeb(child.stdout).pipeThrough(tee("a2c")));

// ---- client handlers
const stats = { permissions: [] };
const app = client({ name: "acp-spike" })
  .onRequest(methods.client.session.requestPermission, async ({ params }) => {
    const opts = params.options ?? [];
    const pick = opts.find((o) => o.kind === "allow_once") ?? opts[0];
    stats.permissions.push({ scenario, toolCallId: params.toolCall?.toolCallId, options: opts.map((o) => o.kind + ":" + o.name) });
    return { outcome: pick ? { outcome: "selected", optionId: pick.optionId } : { outcome: "cancelled" } };
  })
  .onNotification(methods.client.session.update, async ({ params }) => {
    const u = params.update;
    const extra = u.sessionUpdate === "tool_call" ? ` kind=${u.kind} title=${(u.title ?? "").slice(0, 50)}` : u.sessionUpdate === "tool_call_update" ? ` status=${u.status}` : "";
    if (u.sessionUpdate !== "agent_message_chunk" && u.sessionUpdate !== "agent_thought_chunk") console.log(`  [${scenario}] update ${u.sessionUpdate}${extra}`);
  });

const mcp = { name: "ping-mcp", command: process.execPath, args: [path.join(HERE, "ping-mcp.mjs")], env: [] };
const results = {};
const conn = app.connect(stream);
const cx = conn.agent;
const req = (m, p) => cx.request(m, p);
let sid;

async function turn(name, text, { cancelAfterMs } = {}) {
  scenario = name; console.log(`== ${name}`);
  const p = req(methods.agent.session.prompt, { sessionId: sid, prompt: [{ type: "text", text }] });
  if (cancelAfterMs) { await sleep(cancelAfterMs); await cx.notify(methods.agent.session.cancel, { sessionId: sid }); }
  const r = await Promise.race([p, sleep(240000).then(() => ({ stopReason: "CLIENT_TIMEOUT_240s" }))]);
  results[name] = r.stopReason; console.log(`   -> stopReason ${r.stopReason}`);
  return r;
}

try {
  scenario = "initialize";
  const init = await req(methods.agent.initialize, { protocolVersion: PROTOCOL_VERSION, clientCapabilities: mode === "sub" ? { subagents: {} } : {}, clientInfo: { name: "acp-spike", version: "0.0.1" } });
  console.log("init", JSON.stringify(init).slice(0, 800));
  if (mode === "probe" || mode === "run" || mode === "sub") {
    scenario = "session-new";
    const ns = await req(methods.agent.session.new, { cwd: SANDBOX, mcpServers: [mcp] });
    sid = ns.sessionId; console.log("session", sid);
    console.log("newSession", JSON.stringify(ns).slice(0, 2500));
    if (mode === "sub") {
      await req(methods.agent.session.setMode, { sessionId: sid, modeId: "default" });
      await req(methods.agent.session.setConfigOption, { sessionId: sid, configId: "model", value: "haiku" });
      await turn("c-subagent-with-capability", "Use a subagent (the Agent/Task tool) to count the files in this folder and report the number.");
      await sleep(3000);
    }
    if (mode === "run") {
      const trySet = async (name, m, p) => { scenario = name; try { await req(m, p); console.log(name, "ok"); results[name] = "ok"; } catch (e) { console.log(name, "ERR", e.message); results[name] = "ERR " + e.message; } };
      await trySet("set-mode", methods.agent.session.setMode, { sessionId: sid, modeId: "default" });
      if (process.env.SPIKE_MODEL) await trySet("set-model", methods.agent.session.setConfigOption, { sessionId: sid, configId: process.env.SPIKE_MODEL_OPT ?? "model", value: process.env.SPIKE_MODEL });
      await sleep(1500);
      await turn("a-file-edit", "Create notes.txt containing the word alpha, then change alpha to beta with an edit.");
      await turn("b-shell", "Run `git status` and `node --version` in the shell and tell me the output.");
      await turn("c-subagent", "Use a subagent (the Agent/Task tool) to count the files in this folder and report the number.");
      await turn("d-background", "Start `node -e \"setTimeout(()=>console.log('done'),8000)\"` as a background shell command, tell me it started, then end your turn.");
      scenario = "d-background-after"; console.log("waiting 20s after turn for late messages"); await sleep(20000);
      await turn("e-mcp-ping", "Call the ping tool.");
      await turn("f-slash-context", "/context");
      await turn("g-cancel", "Count slowly from 1 to 30: use the shell to run `sleep 2` between each number and print each number as you go.", { cancelAfterMs: 5000 });
      await sleep(3000);
    }
  } else if (mode === "reopen") {
    sid = process.argv[3];
    for (const [name, m, p] of [
      ["load", methods.agent.session.load, { sessionId: sid, cwd: SANDBOX, mcpServers: [] }],
      ["resume", methods.agent.session.resume, { sessionId: sid, cwd: SANDBOX, mcpServers: [] }],
      ["list", methods.agent.session.list, { cwd: SANDBOX }],
    ]) { scenario = "reopen-" + name; try { const r = await req(m, p); console.log(name, "OK", JSON.stringify(r).slice(0, 400)); results[name] = "ok"; } catch (e) { console.log(name, "ERR", e.message, JSON.stringify(e.data ?? "")); results[name] = "ERR " + e.message; } await sleep(2500); }
  }
} catch (e) { console.log("FATAL", e.message, JSON.stringify(e.data ?? "")); results.fatal = e.message; }
console.log("results", JSON.stringify(results)); console.log("permissions", JSON.stringify(stats.permissions));
await sleep(500);
child.kill(); await sleep(500);
for (const f of Object.values(files)) f.end();
process.exit(0);
