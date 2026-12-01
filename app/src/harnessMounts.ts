// The terminal's mount identity (#731, #759): a pure function of the harness
// RECORD. The daemon owns the process and decides whether a spawn is needed
// (it restarts exactly once when the record's restartGen or launch mode
// differs from what the running process started with), so the view keeps no
// "last key" and never infers a restart: a new key only means "remount and
// ensure again", and the ensure attaches to whatever the daemon runs.

import type { Harness } from "./types.ts";

/** The terminal's mount key: harness id, the daemon's `restartGen` (absent =
 *  0) and the launch mode (the tool, or the shell with its argv, #752). The
 *  stored `cmd` is deliberately not part of it: rewriting it never remounts.
 *  Value-equal across content-identical renders. Pure. */
export function mountKeyFor(h: Pick<Harness, "id" | "restartGen" | "launch">): string {
	const launch = h.launch?.mode === "shell" ? `shell:${h.launch.argv.join("\x00")}` : "tool";
	return `${h.id}:${h.restartGen ?? 0}:${launch}`;
}
