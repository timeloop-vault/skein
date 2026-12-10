// Builds the two helper executables Skein bundles as Tauri external
// binaries (#800) and copies them to src-tauri/binaries/ under the
// per-profile names bundle.externalBin expects:
//
//   release  skeind        skein-tray
//   local    skeind-local  skein-tray-local
//   dev      skeind-dev    skein-tray-dev
//
// Per-profile names matter (#293): the Windows installer refuses to run
// while a process of an exe name it installs is alive, and a detached
// daemon of another profile is exactly that.
//
// macOS release/local also get the tray at binaries/macos-helpers/<name>
// (no triple): the bundle places it in Contents/Helpers through
// bundle.macOS.files (tauri.macos.conf.json), not externalBin, because a
// Contents/MacOS executable that creates an NSApplication is registered as
// the app itself and breaks reopening it after Cmd+Q (#917).
//
// Usage: node scripts/build-sidecars.mjs <release|local|dev>
// Env: TAURI_ENV_TARGET_TRIPLE (set by Tauri for before* hooks) picks the
// target; SKEIN_BUILD_VERSION / SKEIN_BUILD_COMMIT pass through to cargo.

import { spawnSync } from "node:child_process";
import { chmodSync, copyFileSync, existsSync, mkdirSync, statSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const SUFFIX = { release: "", local: "-local", dev: "-dev" };
const CRATES = ["skeind", "skein-tray"];

const profile = process.argv[2];
if (!(profile in SUFFIX)) {
	console.error("usage: build-sidecars.mjs <release|local|dev>");
	process.exit(2);
}

const appDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const repoRoot = path.resolve(appDir, "..");
const destDir = path.join(appDir, "src-tauri", "binaries");
const isWindows = process.platform === "win32";
const exe = isWindows ? ".exe" : "";
const cargoProfile = profile === "dev" ? "debug" : "release";

function run(cmd, args, opts = {}) {
	return spawnSync(cmd, args, { cwd: repoRoot, encoding: "utf8", ...opts });
}

function hostTriple() {
	const out = run("rustc", ["-vV"]);
	const m = /^host:\s*(\S+)/m.exec(out.stdout ?? "");
	if (out.status !== 0 || !m) {
		throw new Error("could not read the host triple from `rustc -vV`");
	}
	return m[1];
}

const host = hostTriple();
const triple = process.env.TAURI_ENV_TARGET_TRIPLE || host;

const targetDirOut = run("cargo", ["metadata", "--no-deps", "--format-version", "1"], {
	maxBuffer: 256 * 1024 * 1024,
});
if (targetDirOut.status !== 0) {
	console.error(targetDirOut.stderr);
	process.exit(1);
}
const targetDir = JSON.parse(targetDirOut.stdout).target_directory;
// An explicit --target puts output under target/<triple>/<profile>/.
const useTarget = triple !== host;
const outDir = useTarget
	? path.join(targetDir, triple, cargoProfile)
	: path.join(targetDir, cargoProfile);

const cargoArgs = ["build", "-p", ...CRATES.flatMap((c, i) => (i ? ["-p", c] : [c]))];
if (cargoProfile === "release") cargoArgs.push("--release");
if (useTarget) cargoArgs.push("--target", triple);

const LOCKED = /os error (5|32)\b|Access is denied|being used by another process/i;

// A zero-byte file is the placeholder build.rs leaves so plain cargo
// check/clippy/test works in a fresh checkout; it does not count as a build.
function realCopyExists(dest) {
	return existsSync(dest) && statSync(dest).size > 0;
}

function dest(crate) {
	return path.join(destDir, `${crate}${SUFFIX[profile]}-${triple}${exe}`);
}

function lockedWarning(crate, why) {
	console.warn(
		`warning: ${crate}${SUFFIX[profile]} is running; stop it from the tray icon to pick up the new build (${why})`,
	);
}

console.log(`build-sidecars: cargo ${cargoArgs.join(" ")} (profile ${profile}, ${triple})`);
const build = run("cargo", cargoArgs, { stdio: ["inherit", "inherit", "pipe"] });
if (build.stderr) process.stderr.write(build.stderr);
if (build.status !== 0) {
	if (
		isWindows &&
		LOCKED.test(build.stderr ?? "") &&
		CRATES.every((c) => realCopyExists(dest(c)))
	) {
		for (const c of CRATES)
			lockedWarning(c, "cargo could not replace it; keeping the previous copy");
		process.exit(0);
	}
	console.error("build-sidecars: cargo build failed");
	process.exit(build.status ?? 1);
}

mkdirSync(destDir, { recursive: true });
for (const crate of CRATES) {
	const src = path.join(outDir, `${crate}${exe}`);
	const to = dest(crate);
	try {
		copyFileSync(src, to);
		console.log(`build-sidecars: ${path.relative(appDir, to)}`);
	} catch (err) {
		const busy = ["EBUSY", "EPERM", "EACCES"].includes(err.code);
		if (isWindows && busy && realCopyExists(to)) {
			lockedWarning(crate, `${err.code} on copy; keeping the previous copy`);
			continue;
		}
		console.error(`build-sidecars: copying ${src} -> ${to} failed: ${err.message}`);
		process.exit(1);
	}
}

if (process.platform === "darwin" && profile !== "dev") {
	const helpersDir = path.join(destDir, "macos-helpers");
	const to = path.join(helpersDir, `skein-tray${SUFFIX[profile]}`);
	try {
		mkdirSync(helpersDir, { recursive: true });
		copyFileSync(path.join(outDir, "skein-tray"), to);
		chmodSync(to, 0o755);
		console.log(`build-sidecars: ${path.relative(appDir, to)}`);
	} catch (err) {
		console.error(`build-sidecars: copying the macOS tray helper to ${to} failed: ${err.message}`);
		process.exit(1);
	}
}
