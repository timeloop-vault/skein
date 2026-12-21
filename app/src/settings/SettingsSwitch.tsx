// The one on/off control of the Settings pages (#1037): a real checkbox with
// role="switch", drawn as the mockup's pill. Only the switch itself toggles
// (#1058): its name comes from `aria-labelledby`, pointing at the label span
// SettingsRow (`switchId`, same `id`) or SettingsCard (`headingSwitchId`)
// renders, or from `ariaLabel`, which wins.

import "./SettingsControls.css";
import { switchLabelId } from "./switchLabel.ts";

export interface SettingsSwitchProps {
	id: string;
	checked: boolean;
	onChange: (checked: boolean) => void;
	ariaLabel?: string;
	disabled?: boolean;
}

export const SettingsSwitch = ({
	id,
	checked,
	onChange,
	ariaLabel,
	disabled,
}: SettingsSwitchProps) => (
	<input
		id={id}
		type="checkbox"
		// biome-ignore lint/a11y/useAriaPropsForRole: a native checkbox already exposes its checked state
		role="switch"
		className="set-switch"
		checked={checked}
		disabled={disabled}
		aria-label={ariaLabel}
		aria-labelledby={ariaLabel ? undefined : switchLabelId(id)}
		onChange={(e) => onChange(e.target.checked)}
	/>
);
