// The command the Add host form tells the user to run on the host (#1038).
// Pure: the device name is quoted for the shell of the other computer, a POSIX
// sh or, on Windows, PowerShell / cmd.exe (#1209).

const PLAIN = /^[A-Za-z0-9._-]+$/;

// PowerShell reads `$`, backtick and curly double quotes inside double quotes;
// cmd.exe reads `%`.
const NOT_IN_DOUBLE_QUOTES = /[$`%\u201c\u201d\u201e]/;
// PowerShell ends a single-quoted string at any of these; doubling escapes it.
const PS_SINGLE_QUOTES = /['\u2018\u2019\u201a\u201b]/g;
// cmd.exe ignores single quotes, so these would act as operators there.
const CMD_OPERATORS = /[&|<>^]/;

export type PairShell = "posix" | "windows";

/** Why the command is limited: it runs in PowerShell only, or there is none. */
export type PairNote = "powershell-only" | "unusable-name";

export interface PairCommand {
	command: string;
	note?: PairNote;
}

export const PAIR_COMMAND_PLACEHOLDER = "skeind pair --name <this device's name>";

/** Quote `name` for POSIX sh unless it is only [A-Za-z0-9._-]. */
export function shellQuote(name: string): string {
	if (PLAIN.test(name)) return name;
	return `'${name.replaceAll("'", "'\\''")}'`;
}

// Windows shells share no spelling for a `"` or a trailing backslash, and a
// single-quoted name must not hold anything cmd.exe would run. A leading `-`
// is quoted: PowerShell can reinterpret a bare one.
function windowsCommand(name: string): PairCommand {
	const unusable: PairCommand = { command: PAIR_COMMAND_PLACEHOLDER, note: "unusable-name" };
	if (PLAIN.test(name) && !name.startsWith("-")) return { command: `skeind pair --name ${name}` };
	if (name.includes('"') || name.endsWith("\\")) return unusable;
	if (!NOT_IN_DOUBLE_QUOTES.test(name)) return { command: `skeind pair --name "${name}"` };
	if (CMD_OPERATORS.test(name)) return unusable;
	const quoted = name.replace(PS_SINGLE_QUOTES, "$&$&");
	return { command: `skeind pair --name '${quoted}'`, note: "powershell-only" };
}

/** `skeind pair --name <name>`; the placeholder form while the name is empty. */
export function pairCommand(deviceName: string, shell: PairShell = "posix"): PairCommand {
	const name = deviceName.trim();
	if (name === "") return { command: PAIR_COMMAND_PLACEHOLDER };
	if (shell === "windows") return windowsCommand(name);
	return { command: `skeind pair --name ${shellQuote(name)}` };
}
