// Settings > This computer (#1210): the "Accept connections" card, then
// `children` (pairing and devices), then the help for a failing connection.

import type { ReactNode } from "react";
import { isWindows } from "../shortcuts.ts";
import { AcceptCard } from "./AcceptCard.tsx";
import { isLoopback } from "./addressModel.ts";
import { ConnectHelpCard } from "./ConnectHelpCard.tsx";
import { FirewallCard } from "./FirewallCard.tsx";
import { useAcceptControls } from "./useAcceptControls.ts";

export const AcceptSection = ({ children }: { children: ReactNode }) => {
	const controls = useAcceptControls();
	const { status, program } = controls;
	// No other computer can connect there, so there is nothing to check.
	const localOnly = isLoopback(status?.address ?? "");
	return (
		<>
			<AcceptCard controls={controls} />
			{children}
			{status?.state === "listening" && !localOnly && (
				<ConnectHelpCard address={status.address} port={status.port} />
			)}
			{isWindows && status && !localOnly && <FirewallCard port={status.port} program={program} />}
		</>
	);
};
