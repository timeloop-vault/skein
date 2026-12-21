import { BranchTemplateSettings } from "../../SettingsAgents.tsx";
import type { SettingsDialogProps } from "../dialogProps.ts";

export const RoomsPage = (p: SettingsDialogProps) => (
	<BranchTemplateSettings branchTemplate={p.branchTemplate} onBranchTemplate={p.onBranchTemplate} />
);
