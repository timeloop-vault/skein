// "Another computer cannot connect?" (#1210), shown while listening.

import { SettingsCard, SettingsRow } from "../settings/SettingsRows.tsx";
import { checkCommands } from "./firewallCommand.ts";

export const ConnectHelpCard = ({
	address,
	port,
}: {
	address: string | undefined;
	port: number;
}) => {
	const commands = checkCommands(address, port);
	return (
		<SettingsCard heading="Another computer cannot connect?">
			<SettingsRow
				wide
				label="Check from the other computer"
				help="If the command fails or times out, the port cannot be reached."
				control={
					<div className="sk-accept-help">
						<span>Windows (TcpTestSucceeded must be True):</span>
						<code className="set-mono">{commands.windows}</code>
						<span>macOS and Linux:</span>
						<code className="set-mono">{commands.unix}</code>
					</div>
				}
			/>
			<SettingsRow
				wide
				label="Possible causes"
				control={
					<ol className="sk-accept-causes">
						<li>The other computer is not on the same network or VPN.</li>
						<li>
							The VPN's access rules do not allow this port. In Tailscale these are the access
							controls of the tailnet, changed by its admin.
						</li>
						<li>A firewall on this computer blocks the port.</li>
					</ol>
				}
			/>
		</SettingsCard>
	);
};
