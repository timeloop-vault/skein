// Sends the security notices of accepting connections (#1210) as OS
// notifications, whatever the notifyOs setting says. Keeps the accept store
// running for as long as the app does.

import { useEffect } from "react";
import { enqueueOsNotification } from "../notifications.tsx";
import { type AcceptNotice, devicePairedNotice, turnedOnNotice } from "./acceptNotices.ts";
import { listenDevicePaired } from "./api.ts";
import { acceptStore } from "./appAcceptStore.ts";

const send = (n: AcceptNotice): void => {
	console.info(`[skein] ${n.title}`);
	enqueueOsNotification(n.title, n.body);
};

export function useAcceptNotices() {
	useEffect(() => {
		let previous = acceptStore.getSnapshot();
		const unsubscribe = acceptStore.subscribe(() => {
			const next = acceptStore.getSnapshot();
			const notice = turnedOnNotice(previous, next);
			previous = next;
			if (notice) send(notice);
		});
		let disposed = false;
		let unlisten: (() => void) | undefined;
		void listenDevicePaired((p) => send(devicePairedNotice(p.name))).then((u) => {
			if (disposed) u();
			else unlisten = u;
		});
		return () => {
			disposed = true;
			unlisten?.();
			unsubscribe();
		};
	}, []);
}
