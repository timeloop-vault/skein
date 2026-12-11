// A2A v1.0 server in front of ONE Claude Code ACP adapter process (spike #935).
// Mapping: contextId <-> ACP session; one A2A task per session/prompt turn.
// Env: A2A_TOKEN (required, static bearer), A2A_PORT (default 0 = random), A2A_LOG (jsonl path).
import { spawn } from "node:child_process";
import { mkdirSync, writeFileSync, existsSync as _ex, createWriteStream } from "node:fs";
import path from "node:path";
import crypto from "node:crypto";
import { fileURLToPath } from "node:url";
import { Readable, Writable } from "node:stream";
import express from "express";
import { client as acpClient, ndJsonStream, methods, PROTOCOL_VERSION } from "@agentclientprotocol/sdk";
import { TaskState, Role } from "@a2a-js/sdk";
import { DefaultRequestHandler, InMemoryTaskStore, DefaultExecutionEventBusManager, AgentEvent } from "@a2a-js/sdk/server";
import { restHandler, agentCardHandler } from "@a2a-js/sdk/server/express";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "..");
const SANDBOX = path.join(ROOT, "sandbox-a2a");
mkdirSync(path.join(ROOT, "logs"), { recursive: true });
mkdirSync(SANDBOX, { recursive: true });
if (!_ex(path.join(SANDBOX, "readme.txt"))) writeFileSync(path.join(SANDBOX, "readme.txt"), "hello one\n");
const TOKEN = process.env.A2A_TOKEN;
if (!TOKEN) { console.error("A2A_TOKEN is required"); process.exit(2); }
const MODEL = process.env.A2A_MODEL ?? "haiku";
const slog = createWriteStream(process.env.A2A_LOG ?? path.join(ROOT, "logs", "a2a-server.jsonl"), { flags: "a" });
const log = (ev, data = {}) => slog.write(JSON.stringify({ t: new Date().toISOString(), ev, ...data }) + "\n");

const now = () => new Date().toISOString();
const textPart = (text) => ({ content: { $case: "text", value: text }, metadata: undefined, filename: "", mediaType: "text/plain" });
const dataPart = (value) => ({ content: { $case: "data", value }, metadata: undefined, filename: "", mediaType: "application/json" });
const agentMsg = (taskId, contextId, parts, metadata) => ({
  messageId: crypto.randomUUID(), contextId, taskId, role: Role.ROLE_AGENT, parts, metadata, extensions: [], referenceTaskIds: [],
});
const TERMINAL = new Set([TaskState.TASK_STATE_COMPLETED, TaskState.TASK_STATE_FAILED, TaskState.TASK_STATE_CANCELED, TaskState.TASK_STATE_REJECTED]);

// ---------------------------------------------------------------- ACP side
const env = { ...process.env }; for (const k of ["ANTHROPIC_API_KEY", "GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "A2A_TOKEN"]) delete env[k];
const adapterJs = path.join(HERE, "node_modules/@agentclientprotocol/claude-agent-acp/dist/index.js");
const adapter = spawn(process.execPath, [adapterJs], { stdio: ["pipe", "pipe", "pipe"], env, cwd: SANDBOX });
adapter.stderr.resume(); // not logged: may contain account details
adapter.on("exit", (code) => log("adapter_exit", { code }));
log("adapter_spawned", { pid: adapter.pid });

const sessionsByContext = new Map(); // contextId -> { sessionId, contextId, turn }
const sessionsById = new Map();
const turns = new Map(); // taskId -> Turn
const busManager = new DefaultExecutionEventBusManager();
const orphanCounts = {};

const app = acpClient({ name: "a2a-bridge" })
  .onRequest(methods.client.session.requestPermission, async ({ params }) => {
    const turn = sessionsById.get(params.sessionId)?.turn;
    if (!turn || turn.done) return { outcome: { outcome: "cancelled" } };
    return turn.askPermission(params);
  })
  .onNotification(methods.client.session.update, async ({ params }) => {
    const turn = sessionsById.get(params.sessionId)?.turn;
    const u = params.update;
    if (!turn || turn.done) { orphanCounts[u.sessionUpdate] = (orphanCounts[u.sessionUpdate] ?? 0) + 1; log("orphan_update", { type: u.sessionUpdate }); return; }
    turn.onUpdate(u);
  });
const conn = app.connect(ndJsonStream(Writable.toWeb(adapter.stdin), Readable.toWeb(adapter.stdout)));
const acp = conn.agent;
const req = (m, p) => acp.request(m, p);
await req(methods.agent.initialize, { protocolVersion: PROTOCOL_VERSION, clientCapabilities: {}, clientInfo: { name: "a2a-bridge", version: "0.0.1" } });

async function sessionFor(contextId) {
  let s = sessionsByContext.get(contextId);
  if (s) return s;
  const ns = await req(methods.agent.session.new, { cwd: SANDBOX, mcpServers: [] });
  await req(methods.agent.session.setMode, { sessionId: ns.sessionId, modeId: "default" });
  await req(methods.agent.session.setConfigOption, { sessionId: ns.sessionId, configId: "model", value: MODEL });
  s = { sessionId: ns.sessionId, contextId, turn: null };
  sessionsByContext.set(contextId, s); sessionsById.set(ns.sessionId, s);
  log("session_new", { contextId, sessionId: ns.sessionId });
  return s;
}

// ---------------------------------------------------------------- one ACP prompt turn == one A2A task
class Turn {
  constructor(session, taskId, contextId) {
    this.session = session; this.taskId = taskId; this.contextId = contextId;
    this.bus = null; this.pending = null; this.done = false; this.cancelRequested = false;
    this.replyText = ""; this.replyStarted = false;
    this.tools = new Map(); this.sentDiffs = new Set(); this.unmapped = {}; this.stopReason = null; this.attached = 0;
    this.blockedWaiters = []; this.donePromise = new Promise((r) => { this.resolveDone = r; });
  }
  publish(ev) { this.bus?.publish(ev); }
  status(state, message, metadata) {
    this.publish(AgentEvent.statusUpdate({ taskId: this.taskId, contextId: this.contextId, status: { state, message, timestamp: now() }, metadata }));
  }
  artifact(artifactId, name, parts, { append = false, lastChunk = true } = {}) {
    this.publish(AgentEvent.artifactUpdate({ taskId: this.taskId, contextId: this.contextId, artifact: { artifactId, name, description: "", parts, metadata: undefined, extensions: [] }, append, lastChunk, metadata: undefined }));
  }
  // resolves when the task next needs input or is finished (execute() stays alive until then)
  blocked() { return (this.done || this.pending) ? Promise.resolve() : new Promise((r) => this.blockedWaiters.push(r)); }
  wake() { const w = this.blockedWaiters; this.blockedWaiters = []; w.forEach((r) => r()); }

  onUpdate(u) {
    switch (u.sessionUpdate) {
      case "agent_message_chunk": {
        if (u.content?.type !== "text") { this.count("agent_message_chunk:" + u.content?.type); return; }
        this.replyText += u.content.text;
        this.artifact("reply", "reply", [textPart(u.content.text)], { append: this.replyStarted, lastChunk: false });
        this.replyStarted = true; return;
      }
      case "tool_call": case "tool_call_update": return this.onTool(u);
      case "plan":
        return this.status(TaskState.TASK_STATE_WORKING, agentMsg(this.taskId, this.contextId, [textPart(`plan: ${u.entries?.length ?? 0} entries`), dataPart({ plan: u.entries })], { acpUpdate: "plan" }));
      case "usage_update":
        return this.status(TaskState.TASK_STATE_WORKING, undefined, { acpUpdate: "usage_update", usage: { used: u.used, size: u.size, cost: u.cost ?? null } });
      default: this.count(u.sessionUpdate); // thoughts, commands, mode/config changes, ...
    }
  }
  count(k) { this.unmapped[k] = (this.unmapped[k] ?? 0) + 1; }
  onTool(u) {
    const prev = this.tools.get(u.toolCallId) ?? {};
    const info = { toolCallId: u.toolCallId, kind: u.kind ?? prev.kind ?? "other", title: u.title ?? prev.title ?? "", status: u.status ?? prev.status ?? "pending" };
    this.tools.set(u.toolCallId, info);
    this.status(TaskState.TASK_STATE_WORKING, agentMsg(this.taskId, this.contextId, [textPart(`tool ${info.status}: ${info.title}`), dataPart(info)], { acpUpdate: u.sessionUpdate }));
    this.diffs(u.toolCallId, u.content);
  }
  diffs(toolCallId, content) {
    (content ?? []).forEach((c, i) => {
      if (c?.type !== "diff") return;
      const d = { path: c.path, oldText: c.oldText ?? null, newText: c.newText };
      const key = `diff-${toolCallId}-${i}`; const sig = JSON.stringify(d);
      if (this.sentDiffs.has(key + sig)) return;
      this.sentDiffs.add(key + sig);
      this.artifact(key, `diff ${c.path}`, [dataPart(d)]);
    });
  }
  askPermission(params) {
    const tc = params.toolCall ?? {};
    const prev = this.tools.get(tc.toolCallId) ?? {};
    const info = { toolCallId: tc.toolCallId, kind: tc.kind ?? prev.kind ?? "other", title: tc.title ?? prev.title ?? "", status: tc.status ?? prev.status ?? "pending" };
    this.tools.set(tc.toolCallId, info);
    this.diffs(tc.toolCallId, tc.content);
    const options = (params.options ?? []).map((o) => ({ optionId: o.optionId, name: o.name, kind: o.kind }));
    return new Promise((resolve) => {
      this.pending = { resolve, options };
      const human = `Permission needed for ${info.kind} "${info.title}". Options: ${options.map((o) => `${o.optionId} (${o.name})`).join(", ")}. ` +
        `Reply on this task with a data part {"optionId": "<id>"} (or a text part equal to an optionId).`;
      this.status(TaskState.TASK_STATE_INPUT_REQUIRED, agentMsg(this.taskId, this.contextId, [textPart(human), dataPart({ type: "permission_request", toolCall: info, rawInput: tc.rawInput ?? null, options })], { acpUpdate: "session/request_permission" }));
      this.wake();
    });
  }
  // returns false when the reply did not name an offered option
  answer(message) {
    if (!this.pending) return false;
    let optionId = null;
    for (const p of message.parts ?? []) {
      const c = p.content;
      if (c?.$case === "data" && typeof c.value?.optionId === "string") optionId = c.value.optionId;
      else if (c?.$case === "text" && !optionId) { const t = c.value.trim(); optionId = this.pending.options.find((o) => o.optionId === t || o.kind === t)?.optionId ?? null; }
    }
    if (!optionId || !this.pending.options.some((o) => o.optionId === optionId)) return false;
    const { resolve } = this.pending; this.pending = null;
    log("permission_answer", { taskId: this.taskId, optionId });
    resolve({ outcome: { outcome: "selected", optionId } });
    return true;
  }
  async run(text) {
    let state, note = "", err = null;
    try {
      const r = await req(methods.agent.session.prompt, { sessionId: this.session.sessionId, prompt: [{ type: "text", text }] });
      this.stopReason = r.stopReason;
    } catch (e) { err = e; this.stopReason = "error"; note = e.message; }
    state = this.cancelRequested && this.stopReason !== "end_turn" ? TaskState.TASK_STATE_CANCELED
      : { end_turn: TaskState.TASK_STATE_COMPLETED, cancelled: TaskState.TASK_STATE_CANCELED, refusal: TaskState.TASK_STATE_REJECTED }[this.stopReason] ?? TaskState.TASK_STATE_FAILED;
    this.finish(state, note);
  }
  finish(state, note) {
    if (this.done) return;
    this.done = true; this.pending = null;
    if (this.replyStarted) this.artifact("reply", "reply", [textPart("")], { append: true, lastChunk: true });
    const parts = [textPart(this.replyText || note || `stopReason=${this.stopReason}`)];
    this.status(state, agentMsg(this.taskId, this.contextId, parts), { acp: { stopReason: this.stopReason, unmappedUpdates: this.unmapped } });
    log("turn_done", { taskId: this.taskId, state: TaskState[state], stopReason: this.stopReason, unmapped: this.unmapped });
    this.session.turn = null;
    this.resolveDone(); this.wake();
    if (this.attached === 0 && this.bus) { this.bus.finished(); busManager.cleanupByTaskId(this.taskId); } // nobody is inside execute(): close the bus ourselves
  }
  async cancel() {
    this.cancelRequested = true;
    if (this.pending) { const { resolve } = this.pending; this.pending = null; resolve({ outcome: { outcome: "cancelled" } }); }
    await acp.notify(methods.agent.session.cancel, { sessionId: this.session.sessionId });
    await Promise.race([this.donePromise, new Promise((r) => setTimeout(r, 20000))]);
    if (!this.done) this.finish(TaskState.TASK_STATE_CANCELED, "cancel timeout");
  }
}

// ---------------------------------------------------------------- A2A executor
const messageText = (m) => (m.parts ?? []).map((p) => (p.content?.$case === "text" ? p.content.value : "")).filter(Boolean).join("\n");
const executor = {
  async execute(rc, bus) {
    const { taskId, contextId } = rc;
    const existing = turns.get(taskId);
    if (rc.task && existing && !existing.done) { // follow-up on a task we hold (INPUT_REQUIRED answer)
      const snapshot = (state, text) => ({ ...rc.task, status: { state, message: text ? agentMsg(taskId, contextId, [textPart(text)]) : rc.task.status?.message, timestamp: now() } });
      existing.bus = bus;
      if (!existing.pending) { // task is WORKING, nothing to answer: this is the "message to a running task" case
        log("followup_to_working_task", { taskId });
        bus.publish(AgentEvent.task(snapshot(TaskState.TASK_STATE_WORKING, "Task is working; message ignored (no queue/steer implemented for taskId follow-ups).")));
        return;
      }
      if (!existing.answer(rc.userMessage)) {
        bus.publish(AgentEvent.task(snapshot(TaskState.TASK_STATE_INPUT_REQUIRED, "Reply did not name an offered optionId; still waiting.")));
        return;
      }
      bus.publish(AgentEvent.task(snapshot(TaskState.TASK_STATE_WORKING, "")));
      existing.attached++;
      try { await existing.blocked(); } finally { existing.attached--; }
      return;
    }
    // new task (new turn)
    const session = await sessionFor(contextId);
    const userMsg = rc.userMessage;
    if (session.turn) { // second message in same context while a turn is open: reject
      log("rejected_busy", { contextId, activeTask: session.turn.taskId });
      bus.publish(AgentEvent.task({ id: taskId, contextId, status: { state: TaskState.TASK_STATE_REJECTED, message: agentMsg(taskId, contextId, [textPart(`Context busy: task ${session.turn.taskId} is still running (state ${session.turn.pending ? "INPUT_REQUIRED" : "WORKING"}). Retry after it finishes.`)]), timestamp: now() }, artifacts: [], history: [userMsg], metadata: { busyWith: session.turn.taskId } }));
      return;
    }
    const turn = new Turn(session, taskId, contextId);
    turn.bus = bus; session.turn = turn; turns.set(taskId, turn);
    bus.publish(AgentEvent.task({ id: taskId, contextId, status: { state: TaskState.TASK_STATE_WORKING, message: undefined, timestamp: now() }, artifacts: [], history: [userMsg], metadata: undefined }));
    turn.attached++;
    turn.run(messageText(userMsg)); // not awaited: the turn outlives this HTTP request
    try { await turn.blocked(); } finally { turn.attached--; }
  },
  async cancelTask(taskId) {
    const turn = turns.get(taskId);
    log("cancel_requested", { taskId, known: !!turn });
    if (turn && !turn.done) await turn.cancel();
  },
};

// ---------------------------------------------------------------- HTTP: card, bearer auth, REST binding
const server = express();
const httpServer = await new Promise((res) => { const s = server.listen(Number(process.env.A2A_PORT ?? 0), "127.0.0.1", () => res(s)); });
const base = `http://127.0.0.1:${httpServer.address().port}`;
const card = {
  name: "Claude Code (ACP bridge)",
  description: "One Claude Code session, driven over ACP and exposed as an A2A agent. contextId = session; one task per prompt turn; permissions surface as INPUT_REQUIRED.",
  version: "0.1.0",
  supportedInterfaces: [{ url: `${base}/rest`, protocolBinding: "HTTP+JSON", tenant: "", protocolVersion: "1.0" }],
  provider: undefined,
  capabilities: { streaming: true, pushNotifications: false, extendedAgentCard: false, extensions: [] },
  securitySchemes: { bearer: { scheme: { $case: "httpAuthSecurityScheme", value: { description: "Static bearer token", scheme: "Bearer", bearerFormat: "opaque" } } } },
  securityRequirements: [{ schemes: { bearer: { list: [] } } }],
  defaultInputModes: ["text/plain", "application/json"],
  defaultOutputModes: ["text/plain", "application/json"],
  skills: [{ id: "code", name: "Coding in a sandbox folder", description: "Read, create and edit files and run shell commands in one working folder; asks permission before acting.", tags: ["coding", "claude-code", "acp"], examples: ["Create hello.txt containing the word hi."], inputModes: ["text/plain"], outputModes: ["text/plain", "application/json"], securityRequirements: [] }],
  signatures: [],
};
const handler = new DefaultRequestHandler(card, new InMemoryTaskStore(), executor, busManager);
const bearer = (req, res, next) => {
  const h = req.header("authorization") ?? "";
  const given = Buffer.from(h.startsWith("Bearer ") ? h.slice(7) : ""); const want = Buffer.from(TOKEN);
  if (given.length === want.length && crypto.timingSafeEqual(given, want)) return next();
  log("auth_rejected", { path: req.path, hadHeader: !!h });
  res.status(401).set("WWW-Authenticate", 'Bearer realm="a2a"').json({ error: { code: 401, status: "UNAUTHENTICATED", message: "Missing or invalid bearer token" } });
};
const user = async () => ({ isAuthenticated: true, userName: "bearer" });
server.use("/.well-known/agent-card.json", agentCardHandler({ agentCardProvider: handler })); // card is public (discovery)
server.use("/rest", bearer, restHandler({ requestHandler: handler, userBuilder: user }));
console.log(`LISTENING ${base}`);
log("listening", { base });

async function shutdown() {
  log("shutdown", { orphanCounts });
  httpServer.close(); try { adapter.kill(); } catch {}
  setTimeout(() => process.exit(0), 300);
}
process.on("SIGTERM", shutdown); process.on("SIGINT", shutdown);
process.stdin.on("end", shutdown); process.stdin.resume(); // parent closing our stdin also stops us
