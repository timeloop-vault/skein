// harnessInputSend — what the webview still does with the #238 seam.
//
// Prompt delivery moved to the daemon (#733): `sendPrompt` only asks it to
// (`harness_send_prompt`), and the daemon gates, pastes, waits, presses
// Enter and retries. No code in the webview writes a submit for a prompt.
// `insertText` stays here: a file drop is a user action that only pastes,
// through the registered terminal.

import { invoke } from "@tauri-apps/api/core";
import { type HarnessKey, splitHarnessKey } from "./daemonKeys.ts";
import { HARNESS_KINDS } from "./data.tsx";
import { checkGate } from "./gateCheck.ts";
import { harnessActivity } from "./harnessActivity.ts";
import type { GateResult } from "./harnessInputGate.ts";
import { checkRegistered } from "./harnessInputGate.ts";
import { harnessInput } from "./harnessInputRegistry.ts";
import { mapDeliveryError, mapDeliveryResult } from "./promptDelivery.ts";
import type { HarnessKind } from "./types.ts";

/// Ask the daemon to send `body` to the harness `key` as a manual prompt (the
/// review Nudge button, a prompt-library item). The daemon re-checks its own
/// gate; the `useSendGateHint` a caller rendered is only a display hint.
/// `images` (#1170) is left out of the command when there are none.
export async function sendPrompt(
	key: HarnessKey,
	body: string,
	images?: readonly { mimeType: string; data: string }[],
): Promise<GateResult> {
	try {
		const { daemon, harnessId } = splitHarnessKey(key);
		const wire = images?.map(({ mimeType, data }) => ({ mimeType, data }));
		return mapDeliveryResult(
			await invoke("harness_send_prompt", {
				daemon,
				harnessId,
				body,
				...(wire?.length ? { images: wire } : {}),
			}),
		);
	} catch (err) {
		return mapDeliveryError(err);
	}
}

/// The held-mail "deliver now" click: ask the daemon to deliver the held
/// mail now. Same answer shape as `sendPrompt`.
export async function deliverMailNow(key: HarnessKey): Promise<GateResult> {
	try {
		const { daemon, harnessId } = splitHarnessKey(key);
		return mapDeliveryResult(await invoke("mail_deliver_now", { daemon, harnessId }));
	} catch (err) {
		return mapDeliveryError(err);
	}
}

/// Paste `text` into the harness's terminal — and only that, never
/// `submit` — after the local registration check and the daemon's
/// `insert` answer for the *current* state. #41's drop-a-file caller: a
/// path dropped mid-turn seeds the input for whatever the user types next,
/// it does not send anything on the harness's behalf.
export async function insertText(
	harnessKey: HarnessKey,
	kind: HarnessKind,
	text: string,
): Promise<GateResult> {
	const local = checkRegistered({
		capabilities: HARNESS_KINDS[kind].capabilities,
		activity: harnessActivity.get(harnessKey),
		registered: harnessInput.target(harnessKey) !== undefined,
	});
	if (local) return local;
	const gate = await checkGate(harnessKey, null, "insert");
	if (!gate.ok) return gate;
	// The await may have outlived the terminal; re-read the target.
	const target = harnessInput.target(harnessKey);
	if (!target) return { ok: false, reason: "this harness's terminal isn't ready yet" };
	target.paste(text);
	return gate;
}
