// A cleanup call (detach, watch stop) that runs when a view unmounts can reach
// a daemon that is already gone: a remote host dropped, was disabled or was
// removed. There is nothing left to clean then, because the daemon drops a
// closed connection's viewers, streams and watches itself. These two messages
// are the shell's answers for "no link" and "no such daemon".

const GONE_MESSAGES = ["the Skein daemon is not connected", "unknown daemon"];

function messageOf(e: unknown): string {
	if (e instanceof Error) return e.message;
	if (typeof e === "string") return e;
	return String(e);
}

export function isDaemonGoneError(e: unknown): boolean {
	const msg = messageOf(e);
	return GONE_MESSAGES.some((m) => msg.includes(m));
}

/** Handles the rejection of a cleanup call: silent when the daemon is gone,
 *  a warning for any other error. Never rejects. */
export function quietWhenDaemonGone(promise: Promise<unknown>, label: string): Promise<void> {
	return promise.then(
		() => undefined,
		(e: unknown) => {
			if (isDaemonGoneError(e)) return;
			console.warn(`[skein] ${label} failed:`, messageOf(e));
		},
	);
}
