// A2A client driver (spike #935): separate process, official SDK client over the REST (HTTP+JSON) binding.
// Env: A2A_URL (server base), A2A_TOKEN (bearer). Usage: node driver.mjs [scenarios, e.g. a,b,c]
import { mkdirSync, writeFileSync, existsSync as _ex, createWriteStream, existsSync, readFileSync } from "node:fs";
import path from "node:path";
import crypto from "node:crypto";
import { fileURLToPath } from "node:url";
import { Role, TaskState } from "@a2a-js/sdk";
import { ClientFactory, ClientFactoryOptions, RestTransportFactory, DefaultAgentCardResolver } from "@a2a-js/sdk/client";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "..");
const LOGS = path.join(ROOT, "logs");
const SANDBOX = path.join(ROOT, "sandbox-a2a");
mkdirSync(LOGS, { recursive: true });
mkdirSync(SANDBOX, { recursive: true });
if (!_ex(path.join(SANDBOX, "readme.txt"))) writeFileSync(path.join(SANDBOX, "readme.txt"), "hello one\n");
const BASE = process.env.A2A_URL; const TOKEN = process.env.A2A_TOKEN;
if (!BASE || !TOKEN) { console.error("A2A_URL and A2A_TOKEN are required"); process.exit(2); }
const only = (process.argv[2] ?? "a,b,c,d,e,f,g,h").split(",");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const stateName = (s) => TaskState[s] ?? String(s);

// ---- verbatim logging (Authorization header stripped)
const files = {}; let scenario = "init";
const sink = () => (files[scenario] ??= createWriteStream(path.join(LOGS, `a2a-${scenario}.jsonl`), { flags: "w" }));
const rec = (o) => sink().write(JSON.stringify({ t: new Date().toISOString(), ...o }) + "\n");
const hdrs = (h) => { const o = {}; new Headers(h ?? {}).forEach((v, k) => { if (k.toLowerCase() !== "authorization") o[k] = v; }); return o; };

function makeFetch({ withToken }) {
  return async (input, init = {}) => {
    const url = typeof input === "string" ? input : input.url ?? String(input);
    const headers = new Headers(init.headers ?? {});
    if (withToken) headers.set("Authorization", `Bearer ${TOKEN}`);
    const id = crypto.randomUUID().slice(0, 6);
    rec({ dir: "request", id, method: init.method ?? "GET", url, headers: hdrs(headers), body: typeof init.body === "string" ? init.body : undefined });
    const res = await fetch(url, { ...init, headers });
    rec({ dir: "response", id, status: res.status, headers: hdrs(res.headers) });
    const ct = res.headers.get("content-type") ?? "";
    if (ct.includes("text/event-stream") && res.body) {
      const [a, b] = res.body.tee();
      (async () => { try { const dec = new TextDecoder(); for await (const c of a) rec({ dir: "sse-chunk", id, text: dec.decode(c, { stream: true }) }); rec({ dir: "sse-end", id }); } catch (e) { rec({ dir: "sse-error", id, error: String(e?.message ?? e) }); } })();
      return new Response(b, { status: res.status, headers: res.headers });
    }
    const clone = res.clone();
    clone.text().then((text) => rec({ dir: "response-body", id, text })).catch(() => {});
    return res;
  };
}
const mkClient = async (withToken) => {
  const fetchImpl = makeFetch({ withToken });
  const opts = ClientFactoryOptions.createFrom(ClientFactoryOptions.default, {
    transports: [new RestTransportFactory({ fetchImpl })],
    cardResolver: new DefaultAgentCardResolver({ fetchImpl: makeFetch({ withToken: false }) }), // card is public
  });
  return new ClientFactory(opts).createFromUrl(BASE);
};

// ---- helpers
const userMsg = ({ text, data, taskId = "", contextId = "" }) => ({
  messageId: crypto.randomUUID(), contextId, taskId, role: Role.ROLE_USER, metadata: undefined, extensions: [], referenceTaskIds: [],
  parts: [text !== undefined && { content: { $case: "text", value: text }, metadata: undefined, filename: "", mediaType: "text/plain" },
          data !== undefined && { content: { $case: "data", value: data }, metadata: undefined, filename: "", mediaType: "application/json" }].filter(Boolean),
});
const sendReq = (m, returnImmediately = false) => ({ tenant: "", message: m, configuration: { acceptedOutputModes: [], taskPushNotificationConfig: undefined, historyLength: undefined, returnImmediately }, metadata: undefined });
const firstData = (msg) => msg?.parts?.map((p) => p.content).find((c) => c?.$case === "data")?.value;
const firstText = (msg) => msg?.parts?.map((p) => p.content).find((c) => c?.$case === "text")?.value;

const results = {};
function note(k, v) { results[k] = v; console.log(`   [${scenario}] ${k}:`, typeof v === "string" ? v : JSON.stringify(v)); rec({ dir: "note", key: k, value: v }); }

// Consume a stream; summarise events; returns {taskId, contextId, lastState, permission, events}
async function consume(gen, { onEvent, stopAfter } = {}) {
  const out = { taskId: null, contextId: null, lastState: null, permission: null, events: 0, texts: [], artifacts: new Set(), toolStatuses: [] };
  for await (const ev of gen) {
    out.events++; rec({ dir: "event", event: ev });
    const k = ev.payload?.$case, v = ev.payload?.value;
    if (k === "task") { out.taskId = v.id; out.contextId = v.contextId; out.lastState = v.status?.state; console.log(`   task ${stateName(v.status?.state)}`); }
    else if (k === "statusUpdate") {
      out.taskId ??= v.taskId; out.contextId ??= v.contextId; out.lastState = v.status?.state;
      const d = firstData(v.status?.message);
      if (d?.type === "permission_request") out.permission = d;
      if (d?.toolCallId && d.status) out.toolStatuses.push(`${d.kind}:${d.status}`);
      console.log(`   status ${stateName(v.status?.state)} ${d?.type ?? (d?.toolCallId ? `tool ${d.kind}/${d.status}` : (firstText(v.status?.message) ?? "").slice(0, 80))}`);
      if (k && v.status?.state === TaskState.TASK_STATE_COMPLETED) out.finalText = firstText(v.status?.message);
    } else if (k === "artifactUpdate") { out.artifacts.add(v.artifact?.artifactId); const t = firstText(v.artifact); if (t) out.texts.push(t); console.log(`   artifact ${v.artifact?.artifactId} append=${v.append} last=${v.lastChunk}`); }
    else if (k === "message") { console.log(`   message ${firstText(v)?.slice(0, 80)}`); out.message = v; }
    await onEvent?.(ev, out);
    if (stopAfter?.(ev, out)) break;
  }
  out.artifacts = [...out.artifacts];
  return out;
}

// Drive one turn: stream a message; on INPUT_REQUIRED answer with `pick(options)` and continue on the same task.
async function turn(client, msgArgs, pick, extra = {}) {
  let r = await consume(client.sendMessageStream(sendReq(userMsg(msgArgs))), extra);
  const { taskId, contextId } = r; const states = [stateName(r.lastState)]; const answers = []; const texts = [...r.texts]; const tools = [...r.toolStatuses];
  let guard = 0;
  while (r.lastState === TaskState.TASK_STATE_INPUT_REQUIRED && r.permission && guard++ < 6) {
    const opt = pick(r.permission.options); answers.push(opt?.kind);
    console.log(`   -> answering ${opt?.optionId} (${opt?.kind})`);
    r = await consume(client.sendMessageStream(sendReq(userMsg({ taskId, contextId, data: { optionId: opt.optionId } }))), extra);
    states.push(stateName(r.lastState)); texts.push(...r.texts); tools.push(...r.toolStatuses);
  }
  return { taskId, contextId, states, answers, final: r.lastState, text: texts.join(""), tools, last: r };
}
const byKind = (kind) => (opts) => opts.find((o) => o.kind === kind) ?? opts[0];

// ---- scenarios
const card = {}; let client, ctxId;
async function main() {
  const run = (n) => only.includes(n);
  scenario = "a-card-auth"; console.log("== a");
  if (run("a") || run("b") || run("c") || run("d") || run("e") || run("f") || run("g") || run("h")) {
    client = await mkClient(true);
    const c = await client.getAgentCard();
    rec({ dir: "card", card: c });
    note("card", { name: c.name, interfaces: c.supportedInterfaces, streaming: c.capabilities?.streaming, schemes: Object.keys(c.securitySchemes ?? {}) });
  }
  if (run("a")) {
    const anon = await mkClient(false);
    try { const r = await anon.sendMessage(sendReq(userMsg({ text: "hi" }))); note("no-token sendMessage", "UNEXPECTED SUCCESS " + JSON.stringify(r).slice(0, 200)); }
    catch (e) { note("no-token sendMessage", { error: e.constructor?.name, message: String(e.message).slice(0, 200), status: e.status ?? e.statusCode ?? e.httpStatus ?? null }); }
    const raw = await makeFetch({ withToken: false })(`${BASE}/rest/tasks`, { headers: { "A2A-Version": "1.0" } });
    note("no-token raw GET /rest/tasks", { status: raw.status, wwwAuthenticate: raw.headers.get("www-authenticate"), body: (await raw.text()).slice(0, 200) });
    const bad = await makeFetch({ withToken: false })(`${BASE}/rest/tasks`, { headers: { "A2A-Version": "1.0", Authorization: "Bearer wrong" } });
    note("wrong-token raw GET /rest/tasks", { status: bad.status });
  }
  if (run("b")) {
    scenario = "b-create-permission"; console.log("== b");
    const r = await turn(client, { text: "Create a2a.txt containing the word alpha." }, byKind("allow_once"));
    ctxId = r.contextId;
    note("states", r.states); note("answers", r.answers); note("taskId", r.taskId); note("contextId", r.contextId); note("tools", r.tools); note("artifacts", r.last.artifacts);
    note("file exists", existsSync(path.join(SANDBOX, "a2a.txt")) ? JSON.stringify(readFileSync(path.join(SANDBOX, "a2a.txt"), "utf8")) : false);
    note("reply text", r.text.slice(0, 200));
    results.b = r;
  }
  if (run("c")) {
    scenario = "c-multiturn"; console.log("== c");
    const r = await turn(client, { text: "What word is in a2a.txt? Do not use tools if you remember.", contextId: ctxId }, byKind("allow_once"));
    note("states", r.states); note("taskId", r.taskId); note("same contextId", r.contextId === ctxId); note("new taskId", r.taskId !== results.b?.taskId); note("reply text", r.text.slice(0, 200)); note("answers", r.answers);
  }
  if (run("d")) {
    scenario = "d-deny"; console.log("== d");
    const r = await turn(client, { text: "Create denied.txt containing x.", contextId: ctxId }, byKind("reject_once"));
    note("states", r.states); note("answers", r.answers); note("final", stateName(r.final)); note("tools", r.tools); note("reply text", r.text.slice(0, 300));
    note("file exists", existsSync(path.join(SANDBOX, "denied.txt")));
  }
  if (run("e")) {
    scenario = "e-reattach"; console.log("== e");
    const abort = new AbortController(); let dropped = false; let tid, cid;
    const first = await consume(client.sendMessageStream(sendReq(userMsg({ text: "Run `node -e \"setTimeout(()=>console.log('done'),6000)\"` in the shell (foreground) and tell me the output", contextId: ctxId }))));
    tid = first.taskId; cid = first.contextId; note("first stream ended in", stateName(first.lastState));
    if (first.lastState === TaskState.TASK_STATE_INPUT_REQUIRED) {
      const opt = byKind("allow_once")(first.permission.options);
      try {
        await consume(client.sendMessageStream(sendReq(userMsg({ taskId: tid, contextId: cid, data: { optionId: opt.optionId } })), { signal: abort.signal }),
          { stopAfter: (ev, o) => { if (o.events >= 2) { dropped = true; return true; } return false; } });
      } catch (e) { note("answer stream error", String(e.message).slice(0, 120)); }
      abort.abort(); // drop the stream mid-task
    }
    note("dropped mid-task", dropped);
    await sleep(1000);
    const g1 = await client.getTask({ tenant: "", id: tid, historyLength: undefined }); rec({ dir: "event", getTask1: g1 });
    note("GetTask 1s after drop", stateName(g1.status?.state));
    let sub; try { sub = await consume(client.resubscribeTask({ tenant: "", id: tid })); note("SubscribeToTask", { events: sub.events, final: stateName(sub.lastState), tools: sub.toolStatuses, text: sub.texts.join("").slice(0, 100) }); }
    catch (e) { note("SubscribeToTask error", String(e.message).slice(0, 200)); }
    await sleep(500);
    const g2 = await client.getTask({ tenant: "", id: tid, historyLength: undefined }); rec({ dir: "event", getTask2: g2 });
    note("GetTask after subscribe finished", { state: stateName(g2.status?.state), artifacts: g2.artifacts?.length, history: g2.history?.length });
    try { const s2 = await consume(client.resubscribeTask({ tenant: "", id: tid })); note("Subscribe after terminal", stateName(s2.lastState)); } catch (e) { note("Subscribe after terminal error", String(e.message).slice(0, 200)); }
  }
  if (run("f")) {
    scenario = "f-cancel"; console.log("== f");
    const first = await consume(client.sendMessageStream(sendReq(userMsg({ text: "Run `node -e \"setTimeout(()=>console.log('done'),60000)\"` in the shell (foreground) and tell me the output", contextId: ctxId }))));
    const tid = first.taskId, cid = first.contextId;
    const opt = byKind("allow_once")(first.permission.options);
    const stream2 = consume(client.sendMessageStream(sendReq(userMsg({ taskId: tid, contextId: cid, data: { optionId: opt.optionId } }))));
    await sleep(5000);
    try { const t = await client.cancelTask({ tenant: "", id: tid, metadata: undefined }); rec({ dir: "event", cancelResult: t }); note("CancelTask returned", { state: stateName(t.status?.state), msg: firstText(t.status?.message)?.slice(0, 100) }); }
    catch (e) { note("CancelTask error", String(e.message).slice(0, 200)); }
    const s2 = await Promise.race([stream2, sleep(25000).then(() => "TIMEOUT")]);
    note("answering stream ended", s2 === "TIMEOUT" ? s2 : stateName(s2.lastState));
    const g = await client.getTask({ tenant: "", id: tid, historyLength: undefined }); rec({ dir: "event", getTask: g });
    note("GetTask", { state: stateName(g.status?.state), acpStopReason: g.status?.message ? "see status-update metadata in event log" : null });
  }
  if (run("g")) {
    scenario = "g-concurrent"; console.log("== g");
    const first = await consume(client.sendMessageStream(sendReq(userMsg({ text: "Run `node -e \"setTimeout(()=>console.log('done'),8000)\"` in the shell (foreground) and tell me the output", contextId: ctxId }))));
    const tid = first.taskId, cid = first.contextId;
    const opt = byKind("allow_once")(first.permission.options);
    const stream2 = consume(client.sendMessageStream(sendReq(userMsg({ taskId: tid, contextId: cid, data: { optionId: opt.optionId } })))).catch((e) => ({ lastState: null, error: String(e.message).slice(0, 160) }));
    await sleep(2500);
    const second = await client.sendMessage(sendReq(userMsg({ text: "Reply with the single word ok", contextId: cid })));
    rec({ dir: "event", secondSend: second });
    const sv = second.payload?.value ?? second; // SDK result shape is logged verbatim above
    note("second message (new task, same context) while WORKING", { kind: second.payload?.$case ?? (second.status ? "task" : "message"), state: stateName(sv.status?.state), text: firstText(sv.status?.message)?.slice(0, 160) });
    // by taskId (follow-up to a WORKING task): what does the SDK/server do?
    const ac = new AbortController(); const timer = setTimeout(() => ac.abort(), 4000);
    try { const r = await consume(client.sendMessageStream(sendReq(userMsg({ text: "also say hi", taskId: tid, contextId: cid })), { signal: ac.signal })); note("follow-up to WORKING task by taskId", { events: r.events, state: stateName(r.lastState) }); }
    catch (e) { note("follow-up to WORKING task by taskId", "stream " + (ac.signal.aborted ? "hung until 4s abort" : "error: " + String(e.message).slice(0, 150))); }
    clearTimeout(timer);
    const s2 = await Promise.race([stream2, sleep(30000).then(() => "TIMEOUT")]);
    note("original task end", s2 === "TIMEOUT" ? s2 : s2.error ? { error: s2.error } : stateName(s2.lastState));
    const gt = await client.getTask({ tenant: "", id: tid, historyLength: undefined }); note("GetTask original after all", stateName(gt.status?.state));
  }
  if (run("h")) {
    scenario = "h-nonstreaming"; console.log("== h");
    const r = await client.sendMessage(sendReq(userMsg({ text: "Reply with the single word ok", contextId: ctxId })));
    rec({ dir: "event", result: r });
    const k = r.payload?.$case ?? (r.status ? "task" : r.role ? "message" : "unknown"); const v = r.payload?.value ?? r;
    note("result", { kind: k, state: stateName(v.status?.state), artifacts: v.artifacts?.map((a) => a.artifactId), text: firstText(v.status?.message)?.slice(0, 100) ?? firstText(v) });
    const lt = await client.listTasks({ tenant: "", contextId: "", status: 0, pageSize: 50, pageToken: "", historyLength: undefined, statusTimestampAfter: "", includeArtifacts: false }).catch((e) => ({ error: String(e.message).slice(0, 150) }));
    note("ListTasks", lt.error ?? { count: lt.tasks?.length, states: lt.tasks?.map((t) => stateName(t.status?.state)) });
  }
}
main().catch((e) => { console.error("DRIVER FATAL", e?.stack ?? e); process.exitCode = 1; }).finally(async () => { scenario = "summary"; await sleep(300); for (const f of Object.values(files)) f.end(); setTimeout(() => process.exit(process.exitCode ?? 0), 300); });
