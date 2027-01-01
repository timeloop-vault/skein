// The PowerShell command that lets skeind through Windows Firewall (#1210).
// Skein never runs it; the user does. Pure.

// PowerShell also ends a single-quoted string at the curly single quotes.
const quote = (text: string): string => `'${text.replace(/['\u2018\u2019\u201a\u201b]/g, "$&$&")}'`;

export function firewallCommand(port: number, program: string): string {
	return `New-NetFirewallRule -DisplayName "Skein (skeind)" -Direction Inbound -Action Allow -Protocol TCP -LocalPort ${port} -Program ${quote(program)}`;
}

/** The commands that test the port from the other computer. */
export function checkCommands(address: string | undefined, port: number) {
	const host = address === undefined || /^(0\.0\.0\.0|::)$/.test(address) ? "<address>" : address;
	return {
		windows: `Test-NetConnection ${host} -Port ${port}`,
		unix: `nc -vz ${host} ${port}`,
	};
}
