// Builds the Tauri v2 updater manifest (latest.json) from a release's *.sig
// assets. #817: the three matrix builds each read-modify-write latest.json
// and could drop a platform; this runs once after all builds, so by
// construction there is no race. The shape mirrors what tauri-action
// produced (v0.5.17).
//
// Usage: node updater-manifest.mjs --tag vX.Y.Z --repo owner/name --sig-dir <dir> --out <file>
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { parseArgs } from "node:util";

const { values } = parseArgs({
	options: {
		tag: { type: "string" },
		repo: { type: "string" },
		"sig-dir": { type: "string" },
		out: { type: "string" },
	},
});
for (const k of ["tag", "repo", "sig-dir", "out"]) {
	if (!values[k]) {
		console.error(`missing --${k}`);
		process.exit(2);
	}
}

// Platform keys in output order, with the asset suffix each comes from.
const PLATFORMS = [
	["linux-x86_64", ".AppImage"],
	["linux-x86_64-appimage", ".AppImage"],
	["linux-x86_64-deb", ".deb"],
	["linux-x86_64-rpm", ".rpm"],
	["windows-x86_64", ".msi"],
	["windows-x86_64-msi", ".msi"],
	["windows-x86_64-nsis", "-setup.exe"],
	["darwin-aarch64", ".app.tar.gz"],
	["darwin-aarch64-app", ".app.tar.gz"],
];

const dir = values["sig-dir"];
const sigs = readdirSync(dir).filter((f) => f.endsWith(".sig"));
const base = `https://github.com/${values.repo}/releases/download/${values.tag}`;

const problems = [];
const found = new Map();
for (const suffix of new Set(PLATFORMS.map(([, s]) => s))) {
	const hits = sigs.filter((f) => f.endsWith(`${suffix}.sig`));
	if (hits.length !== 1) {
		problems.push(`expected exactly one *${suffix}.sig, found ${hits.length}`);
	} else {
		found.set(suffix, hits[0]);
	}
}
if (problems.length > 0) {
	console.error(`updater manifest not written:\n  ${problems.join("\n  ")}`);
	process.exit(1);
}

const platforms = {};
for (const [key, suffix] of PLATFORMS) {
	const sigFile = found.get(suffix);
	const asset = sigFile.slice(0, -".sig".length);
	platforms[key] = {
		signature: readFileSync(join(dir, sigFile), "utf8"),
		url: `${base}/${encodeURIComponent(asset)}`,
	};
}

const manifest = {
	version: values.tag.replace(/^v/, ""),
	notes: "",
	pub_date: new Date().toISOString(),
	platforms,
};
writeFileSync(values.out, `${JSON.stringify(manifest, null, 2)}\n`);
