// The "Windows Firewall" card (#1210). Skein adds no rule itself.

import { useCopy } from "../hosts/useCopy.ts";
import { SettingsCard, SettingsRow } from "../settings/SettingsRows.tsx";
import { firewallCommand } from "./firewallCommand.ts";

export const FirewallCard = ({ port, program }: { port: number; program: string | undefined }) => {
	const { copied, copy } = useCopy();
	const command = program === undefined ? null : firewallCommand(port, program);
	return (
		<SettingsCard heading="Windows Firewall">
			<SettingsRow
				wide
				label="Windows may block other computers without showing any message"
				help="A VPN program may already have added a rule that allows it. Run this command only when the other computer cannot connect and the VPN's access rules are fine. Open PowerShell as administrator."
				control={
					command === null ? (
						<span>Skein could not read where skeind is, so it cannot show the command.</span>
					) : (
						<div className="sk-accept-command">
							<code className="set-mono">{command}</code>
							<button
								type="button"
								className="sk-btn"
								aria-label="Copy the command"
								onClick={() => copy(command)}
							>
								{copied ? "Copied" : "Copy"}
							</button>
						</div>
					)
				}
			/>
		</SettingsCard>
	);
};
