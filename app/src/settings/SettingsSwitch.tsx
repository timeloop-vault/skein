// The one on/off control of the Settings pages (#1037): a real checkbox with
// role="switch", drawn as the mockup's pill. Label it through SettingsRow's
// `htmlFor` (pass the same `id`) or `ariaLabel`.

import "./SettingsControls.css";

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
		onChange={(e) => onChange(e.target.checked)}
	/>
);
