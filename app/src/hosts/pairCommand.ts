// The command the Add host form tells the user to run on the host (#1038).
// Pure: the device name is quoted for a POSIX sh, the host's login shell.

const PLAIN = /^[A-Za-z0-9._-]+$/;

export const PAIR_COMMAND_PLACEHOLDER = "skeind pair --name <this device's name>";

/** Quote `name` for POSIX sh unless it is only [A-Za-z0-9._-]. */
export function shellQuote(name: string): string {
	if (PLAIN.test(name)) return name;
	return `'${name.replaceAll("'", "'\\''")}'`;
}

/** `skeind pair --name <name>`; the placeholder form while the name is empty. */
export function pairCommand(deviceName: string): string {
	const name = deviceName.trim();
	if (name === "") return PAIR_COMMAND_PLACEHOLDER;
	return `skeind pair --name ${shellQuote(name)}`;
}
