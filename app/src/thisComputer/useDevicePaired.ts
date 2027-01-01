// `skein://device-paired` of this computer, for as long as the caller is
// mounted (#1210).

import { useEffect, useRef } from "react";
import { listenDevicePaired } from "./api.ts";
import type { DevicePaired } from "./types.ts";

export function useDevicePaired(cb: (p: DevicePaired) => void): void {
	const latest = useRef(cb);
	latest.current = cb;
	useEffect(() => {
		let gone = false;
		let unlisten: (() => void) | undefined;
		listenDevicePaired((p) => latest.current(p))
			.then((un) => {
				if (gone) un();
				else unlisten = un;
			})
			.catch((e) => console.error("[skein] device-paired listener failed", e));
		return () => {
			gone = true;
			unlisten?.();
		};
	}, []);
}
