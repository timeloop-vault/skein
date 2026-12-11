// Launcher: random token (never printed), server on a random 127.0.0.1 port, then the driver. Usage: node run.mjs [scenarios]
import { spawn } from "node:child_process";
import crypto from "node:crypto";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const token = crypto.randomBytes(24).toString("base64url");
const srv = spawn(process.execPath, [path.join(HERE, "server.mjs")], { cwd: HERE, stdio: ["pipe", "pipe", "inherit"], env: { ...process.env, A2A_TOKEN: token, A2A_PORT: "0" } });
const stop = () => { try { srv.kill(); } catch {} };
process.on("exit", stop);
const base = await new Promise((resolve, reject) => {
  let buf = ""; const to = setTimeout(() => reject(new Error("server did not start in 60s")), 60000);
  srv.stdout.on("data", (d) => { buf += d; const m = buf.match(/LISTENING (\S+)/); if (m) { clearTimeout(to); resolve(m[1]); } });
  srv.on("exit", (c) => reject(new Error("server exited " + c)));
});
console.log("server up at", base, "pid", srv.pid);
const drv = spawn(process.execPath, [path.join(HERE, "driver.mjs"), ...process.argv.slice(2)], { cwd: HERE, stdio: "inherit", env: { ...process.env, A2A_URL: base, A2A_TOKEN: token } });
const code = await new Promise((r) => drv.on("exit", r));
stop();
await new Promise((r) => setTimeout(r, 600));
process.exit(code ?? 0);
