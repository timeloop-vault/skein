// The state and actions of the "Accept connections" controls (#1210).

import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useRef, useState } from "react";
import { confirmDialog } from "../confirmDialog.ts";
import { devicesList } from "../hosts/api.ts";
import type { DeviceEntry } from "../hosts/types.ts";
import { localDaemonId } from "../localDaemon.ts";
import { isWindows } from "../shortcuts.ts";
import {
	acceptErrorText,
	type ListenerChange,
	rebindQuestion,
	turnOffQuestion,
	turnOnConfirm,
	withoutPortError,
} from "./acceptModel.ts";
import {
	type AddressDraft,
	addressOptions,
	chooseDraft,
	liveDraft,
	parsePort,
	selectedAddress,
} from "./addressModel.ts";
import { acceptLocalInfo } from "./api.ts";
import { acceptStore } from "./appAcceptStore.ts";
import type { AcceptChange, AcceptLocalInfo } from "./types.ts";
import { useAcceptStatus } from "./useAcceptStatus.ts";

async function connectedDevices(): Promise<DeviceEntry[] | null> {
	const daemon = localDaemonId();
	if (daemon === null) return null;
	try {
		return (await devicesList(daemon)).devices;
	} catch (e) {
		console.warn("[skein] device list read failed:", e);
		return null;
	}
}

/** The status as of now and who is connected, for a confirm question. The
 *  status is null when it could not be read. */
async function freshConnections() {
	const read = await acceptStore.reload();
	const fresh = read ? acceptStore.getSnapshot() : null;
	const devices = fresh && fresh.connectedDevices > 0 ? await connectedDevices() : null;
	return { fresh, devices };
}

export function useAcceptControls() {
	const status = useAcceptStatus();
	const [info, setInfo] = useState<AcceptLocalInfo | null>(null);
	const [infoError, setInfoError] = useState<string | null>(null);
	const [error, setError] = useState<string | null>(null);
	// The port while it is being edited.
	const [draft, setDraft] = useState<string | null>(null);
	// An address chosen while on, not yet applied.
	const [addressDraft, setAddressDraft] = useState<AddressDraft | null>(null);
	const using = useRef(false);
	// Two clicks on the switch must not ask twice.
	const toggling = useRef(false);

	const refresh = useCallback((): void => {
		void acceptLocalInfo()
			.then((next) => {
				setInfo(next);
				setInfoError(null);
			})
			.catch((e) => setInfoError(`Skein could not read this computer's addresses: ${e}`));
	}, []);

	useEffect(() => {
		refresh();
		void acceptStore.reload();
	}, [refresh]);

	const options = addressOptions(
		info?.addresses ?? null,
		status?.address,
		status?.setByStartCommand,
	);
	const drafted = liveDraft(addressDraft, status, options);
	// What is stored (or preselected), and what the list shows.
	const address = selectedAddress(options, status?.address);
	const shownAddress = drafted ?? address;
	const portText = draft ?? String(status?.port ?? "");

	const apply = async (change: AcceptChange): Promise<void> => {
		setError(null);
		try {
			await acceptStore.change(change);
		} catch (e) {
			setError(acceptErrorText(String(e)));
			// A refused change can still have moved the state (off is applied first).
			void acceptStore.reload();
		}
	};

	const rebind = async (change: ListenerChange): Promise<void> => {
		try {
			const { fresh, devices } = await freshConnections();
			const last = acceptStore.getSnapshot();
			if (last === null) return;
			const question = rebindQuestion(fresh, last, devices, change);
			if (question && !(await confirmDialog(question))) return;
			await apply(change);
		} catch (e) {
			setError(acceptErrorText(String(e)));
		}
	};

	const commitPort = async (): Promise<void> => {
		if (draft === null || status === null) return;
		const port = parsePort(draft);
		if (port === null) {
			setError(acceptErrorText("invalid_port"));
			return;
		}
		setError(withoutPortError);
		if (port !== status.port) await rebind({ port });
		// Keep what was typed since.
		setDraft((d) => (d === draft ? null : d));
	};

	const turnOn = async (): Promise<void> => {
		const port = parsePort(portText);
		if (port === null) return setError(acceptErrorText("invalid_port"));
		if (address === "") return setError(acceptErrorText("address_required"));
		if (!(await confirmDialog(turnOnConfirm({ address, port, isWindows })))) return;
		await apply({ enabled: true, address, port });
		setDraft(null);
		setAddressDraft(null);
	};

	const turnOff = async (): Promise<void> => {
		const { fresh, devices } = await freshConnections();
		const question = turnOffQuestion(fresh, devices);
		if (question && !(await confirmDialog(question))) return;
		await apply({ enabled: false });
		setAddressDraft(null);
	};

	const toggle = async (on: boolean): Promise<void> => {
		if (toggling.current) return;
		toggling.current = true;
		try {
			await (on ? turnOn() : turnOff());
		} catch (e) {
			setError(acceptErrorText(String(e)));
		} finally {
			toggling.current = false;
		}
	};

	const chooseAddress = async (next: string): Promise<void> => {
		if (status === null) return;
		const { draft, save } = chooseDraft(status, next);
		setAddressDraft(draft);
		if (save) await rebind({ address: next });
	};

	const applyAddress = async (): Promise<void> => {
		if (drafted === null || using.current) return;
		using.current = true;
		try {
			await rebind({ address: drafted });
		} finally {
			using.current = false;
		}
	};

	const chooseRoot = async (): Promise<void> => {
		try {
			const picked = await openDialog({
				directory: true,
				multiple: false,
				title: "Pick the workspace root",
				...(status?.workspaceRoot ? { defaultPath: status.workspaceRoot } : {}),
			});
			if (typeof picked === "string") await apply({ workspaceRoot: picked });
		} catch (e) {
			setError(acceptErrorText(String(e)));
		}
	};

	return {
		status,
		program: info?.program,
		options,
		address,
		shownAddress,
		isDraft: drafted !== null,
		applyAddress,
		portText,
		error,
		infoError,
		refresh,
		toggle,
		chooseAddress,
		setPortText: setDraft,
		commitPort,
		chooseRoot,
		clearRoot: () => apply({ workspaceRoot: "" }),
	};
}

export type AcceptControls = ReturnType<typeof useAcceptControls>;
