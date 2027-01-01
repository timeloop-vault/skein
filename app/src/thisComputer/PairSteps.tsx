// What to do on the other computer while a pairing is open (#1210). The
// pairing string is a secret: shown and copied, never stored or logged.

import { useEffect, useState } from "react";
import { useCopy } from "../hosts/useCopy.ts";
import { acceptLocalInfo } from "./api.ts";
import { pairAddress, usableAddresses } from "./pairingModel.ts";
import type { AcceptAddress, AcceptStatus } from "./types.ts";

/** This computer's addresses, read only when they are needed. */
const useLocalAddresses = (wanted: boolean): AcceptAddress[] | null => {
	const [found, setFound] = useState<AcceptAddress[] | null>(null);
	useEffect(() => {
		if (!wanted) return;
		let gone = false;
		acceptLocalInfo()
			.then((info) => {
				if (!gone) setFound(info.addresses);
			})
			.catch((e) => {
				console.warn("[skein] local addresses read failed:", e);
				if (!gone) setFound([]);
			});
		return () => {
			gone = true;
		};
	}, [wanted]);
	return found;
};

export const PairSteps = ({ pairing, status }: { pairing: string; status: AcceptStatus }) => {
	const { copied, copy } = useCopy();
	const target = pairAddress(status);
	const found = useLocalAddresses(target.all);
	const addresses = target.all && found ? usableAddresses(found, target.ipv4Only) : [];
	return (
		<ol className="sk-pair-device-steps">
			<li>Open Skein on the other computer.</li>
			<li>
				Go to Settings &gt; Hosts and choose Add host. Give that computer a device name. You can
				skip the command line step.
			</li>
			<li>
				{target.all ? (
					<>
						For the address, enter one of this computer's addresses:
						{addresses.length > 0 ? (
							<ul>
								{addresses.map((a) => (
									<li key={a}>
										<code>{a}</code>
									</li>
								))}
							</ul>
						) : (
							<span> {found ? "find it in the network settings." : "reading…"} </span>
						)}
					</>
				) : (
					<>
						Enter the address <code>{target.address}</code>.{" "}
					</>
				)}
				Enter the port <code>{status.port}</code>.
			</li>
			<li>
				Paste this pairing string:
				<div className="sk-pair-device-string">
					<code>{pairing}</code>
					<button
						type="button"
						className="sk-btn"
						onClick={() => copy(pairing)}
						aria-label="Copy the pairing string"
					>
						{copied ? "Copied" : "Copy"}
					</button>
				</div>
				Send it to yourself in private, for example in a chat with yourself or a password manager.
				Whoever has it can pair until the code runs out.
			</li>
		</ol>
	);
};
