// `tauri build` for the local profile (npm run tauri:build:local). On macOS
// it adds tauri.local.macos.conf.json, which moves the tray helper into
// Contents/Helpers (#917); Tauri merges tauri.macos.conf.json itself, but
// before any --config file, so the local overrides must come after it.
//
// Usage: node scripts/tauri-build-local.mjs [extra tauri build args]

import { spawnSync } from "node:child_process";

const args = ["tauri", "build", "--config", "src-tauri/tauri.local.conf.json"];
if (process.platform === "darwin") {
	args.push("--config", "src-tauri/tauri.local.macos.conf.json");
}
args.push("--features", "devtools", ...process.argv.slice(2));

// npm exec resolves the local tauri CLI on every OS (tauri.cmd on Windows).
const result = spawnSync("npm", ["exec", "--no", "--", ...args], {
	stdio: "inherit",
	shell: process.platform === "win32",
});
if (result.error) {
	console.error(`tauri-build-local: ${result.error.message}`);
	process.exit(1);
}
process.exit(result.status ?? 1);
