import { useContext } from "react";
import { DaemonTargetContext } from "./daemonTarget.tsx";

/** The display name of the daemon the Settings pages follow (the host chip), or
 *  undefined outside the dialog. */
export const useTargetName = (): string | undefined => useContext(DaemonTargetContext)?.targetName;
