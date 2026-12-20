// A connected host is only `live` to the UI once its rooms of this connection
// are loaded (#989). Until then (first load pending, or failing and being
// retried) its rooms are stubs, and drawing them as live rooms would show
// empty rooms the user could act on. Pure.

import { type HostPresence, hostPresence } from "./hostPresence.ts";
import type { HostView } from "./types.ts";

export function presenceWithLoad(host: HostView, loaded: boolean): HostPresence {
	const p = hostPresence(host);
	if (p.kind !== "live" || loaded) return p;
	return {
		kind: "dimmed",
		card: {
			kind: "connecting",
			title: `Connecting to ${host.name}`,
			body: "",
			action: "none",
		},
	};
}
