// Which harness kinds can read mail, for picking the one harness per room
// that carries the room's reported status (#913).
//
// A kind-only approximation. The daemon's `mail_lead_harness`
// (crates/skein-daemon/src/agent_api/verbs/mail_routing.rs) is stricter: it
// also checks the Settings injection switches and the agent's tool
// allowlist, which the webview does not see. If they disagree, the report
// shows on a harness that did not receive the mail, which is harmless
// because it is display-only.

const MAIL_KINDS: readonly string[] = ["claude", "opencode", "hermes"];

export function canReadMail(kind: string): boolean {
	return MAIL_KINDS.includes(kind);
}
