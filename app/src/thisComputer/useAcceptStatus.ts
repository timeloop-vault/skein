import { useSyncExternalStore } from "react";
import { acceptStore } from "./appAcceptStore.ts";
import type { AcceptStatus } from "./types.ts";

/** This computer's accept status; null until it was read. */
export const useAcceptStatus = (): AcceptStatus | null =>
	useSyncExternalStore(acceptStore.subscribe, acceptStore.getSnapshot);
