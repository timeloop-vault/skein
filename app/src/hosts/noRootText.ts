// What to say about a host that has no workspace root: where to set it.

export const NO_ROOT_FIX = "Set it on that computer, in Settings, This computer.";

export const NO_ROOT_CLI =
	"Without the app: skeind accept on --workspace-root <folder>, or add --workspace-root to the command that starts skeind if it has --listen.";

/** The help line for the named hosts that have no workspace root. */
export const noRootHelp = (names: readonly string[]): string =>
	`No workspace root on ${names.join(", ")}. ${NO_ROOT_FIX} ${NO_ROOT_CLI}`;
