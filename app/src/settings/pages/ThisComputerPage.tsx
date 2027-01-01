import { AcceptSection } from "../../thisComputer/AcceptSection.tsx";
import { PairDeviceCard } from "../../thisComputer/PairDeviceCard.tsx";
import { ThisComputerDevices } from "../../thisComputer/ThisComputerDevices.tsx";
import { SettingsPageHeader } from "../SettingsRows.tsx";

export const ThisComputerPage = () => (
	<>
		<SettingsPageHeader title="This computer" />
		<AcceptSection>
			<PairDeviceCard />
			<ThisComputerDevices />
		</AcceptSection>
	</>
);
