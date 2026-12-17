// Fixture helpers for tests that build keyed rooms and harnesses (#986).

import { asDaemonId, harnessKey, roomKey } from "./daemonKeys.ts";

export const TEST_DAEMON = asDaemonId("d-test");

/** The keyed fields of a client room, for fixtures. */
export const roomKeys = (id: string, daemon = TEST_DAEMON) =>
	({ key: roomKey(daemon, id), daemon }) as const;

/** The key field of a client harness, for fixtures. */
export const harnessKeys = (id: string, daemon = TEST_DAEMON) =>
	({ key: harnessKey(daemon, id) }) as const;
