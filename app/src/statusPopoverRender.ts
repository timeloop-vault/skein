// The one-line popover's content (#132): `harness · agent · state · tasks
// · mail` segments. Split out of statusPopover.ts (#460).

import { formatContextTokens } from "./contextSize.ts";
import { relativeTime } from "./controlCenter/relativeTime.ts";
import { HARNESS_KINDS } from "./data.tsx";
import { statusLabel } from "./harnessActivity.ts";
import { mailPopoverText } from "./mailNudge.ts";
import { reportedWording } from "./reportedStatus/model.ts";
import type { Resolved } from "./statusPopoverResolve.ts";
import type { HarnessKind, Status } from "./types.ts";

const isKind = (k: string): k is HarnessKind => k in HARNESS_KINDS;

export const render = (el: HTMLDivElement, c: Resolved) => {
	el.classList.remove("sk-pop-breakdown");
	el.replaceChildren();
	const seg = (label: string, value: string, valueClass?: string) => {
		if (el.childElementCount > 0) {
			const sep = document.createElement("span");
			sep.className = "sep";
			sep.textContent = "·";
			el.appendChild(sep);
		}
		const k = document.createElement("span");
		k.className = "pk";
		k.textContent = label;
		const v = document.createElement("span");
		if (valueClass) v.className = valueClass;
		v.textContent = value;
		el.append(k, document.createTextNode(" "), v);
	};
	if (c.kind && isKind(c.kind)) seg("harness", HARNESS_KINDS[c.kind].name);
	if (c.agent) seg(c.agent.key, c.agent.value);
	if (c.model) seg("model", c.model); // #342
	if (c.version) seg("version", c.version); // #675
	// #86: "permission needed" (+ tool) rather than the bare word —
	// the dataset value stays the raw Status for the `pv-*` class,
	// only the printed text goes through `statusLabel`. #277:
	// "delegating · N agents" in place of bare "running" likewise.
	if (c.status)
		seg(
			"state",
			statusLabel(c.status as Status, {
				permissionTool: c.tool,
				permissionAgentType: c.agentType,
				workingSubagentCount: c.workingCount,
				workingTaskCount: c.tasks.workingCount,
				question: c.question,
			}),
			`pv-${c.status}`,
		);
	if (c.tasks.text) seg("tasks", c.tasks.text);
	// #368: absent = unknown, never "0".
	if (c.contextTokens !== null) seg("context", formatContextTokens(c.contextTokens));
	// #491: the Claude Code update notice (and any refused auto-restart).
	if (c.update) seg("update", c.update);
	// #329: the tab's unread-mail marker, as a segment rather than its
	// own native tooltip — same one-line style as everything else here.
	if (c.mailCount > 0) seg("mail", mailPopoverText(c.mailCount, c.mailFrom));
	// #913: what the room SAID, on its own lines below the live state. Text
	// comes from agent mail, so it only ever goes through textContent.
	if (c.reported) {
		const line = document.createElement("div");
		line.className = "rp-line";
		line.textContent = `Reported: ${reportedWording(c.reported.state)} · ${relativeTime(c.reported.createdMs, Date.now())}`;
		el.appendChild(line);
		if (c.reported.task) {
			const task = document.createElement("div");
			task.className = "rp-task";
			task.textContent = c.reported.task;
			el.appendChild(task);
		}
	}
};
