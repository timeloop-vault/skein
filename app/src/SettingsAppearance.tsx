// Settings → Appearance: theme, density, the two font sizes and
// copy-on-select. All apply on change.

import { SettingsCard, SettingsPageHeader, SettingsRow } from "./settings/SettingsRows.tsx";
import { SettingsSwitch } from "./settings/SettingsSwitch.tsx";
import type { Density, Theme } from "./types.ts";
import "./settings/SettingsControls.css";

const DENSITY_OPTIONS: { value: Density; label: string; desc: string }[] = [
	{ value: "compact", label: "Compact", desc: "Tightest. More on screen at once." },
	{ value: "regular", label: "Regular", desc: "Default. Balanced spacing." },
	{ value: "comfy", label: "Comfy", desc: "Roomier. Easier to scan." },
];

const THEME_OPTIONS: { value: Theme; label: string }[] = [
	{ value: "dark", label: "Dark" },
	{ value: "light", label: "Light" },
];

const Stepper = ({
	name,
	value,
	min,
	max,
	onChange,
}: {
	name: string;
	value: number;
	min: number;
	max: number;
	onChange: (v: number) => void;
}) => (
	<div className="set-stepper">
		<button
			className="set-stepper-btn"
			type="button"
			aria-label={`Decrease ${name}`}
			onClick={() => onChange(Math.max(min, value - 1))}
			disabled={value <= min}
		>
			−
		</button>
		<span className="set-stepper-value">{value} pt</span>
		<button
			className="set-stepper-btn"
			type="button"
			aria-label={`Increase ${name}`}
			onClick={() => onChange(Math.min(max, value + 1))}
			disabled={value >= max}
		>
			+
		</button>
	</div>
);

export const AppearanceSettings = ({
	theme,
	density,
	fontSize,
	fontMin,
	fontMax,
	chromeFontSize,
	chromeFontMin,
	chromeFontMax,
	onTheme,
	onDensity,
	onFontSize,
	onChromeFontSize,
	copyOnSelect,
	onCopyOnSelect,
}: {
	theme: Theme;
	density: Density;
	fontSize: number;
	fontMin: number;
	fontMax: number;
	chromeFontSize: number;
	chromeFontMin: number;
	chromeFontMax: number;
	onTheme: (v: Theme) => void;
	onDensity: (v: Density) => void;
	onFontSize: (v: number) => void;
	onChromeFontSize: (v: number) => void;
	copyOnSelect: boolean;
	onCopyOnSelect: (v: boolean) => void;
}) => (
	<>
		<SettingsPageHeader title="Appearance" description="Theme, density and font sizes." />
		<SettingsCard heading="Theme">
			<SettingsRow
				labelId="sk-theme-label"
				label="Colour theme"
				help="Applies to the whole window."
				control={
					<div className="set-seg" role="group" aria-labelledby="sk-theme-label">
						{THEME_OPTIONS.map((o) => (
							<button
								key={o.value}
								type="button"
								aria-pressed={theme === o.value}
								onClick={() => onTheme(o.value)}
							>
								{o.label}
							</button>
						))}
					</div>
				}
			/>
		</SettingsCard>
		<SettingsCard heading="Layout">
			<SettingsRow
				label="Density"
				htmlFor="sk-density"
				help="Row height and spacing in lists and tabs."
				control={
					<select
						id="sk-density"
						className="sk-select"
						value={density}
						onChange={(e) => onDensity(e.target.value as Density)}
					>
						{DENSITY_OPTIONS.map((opt) => (
							<option key={opt.value} value={opt.value} title={opt.desc}>
								{opt.label}
							</option>
						))}
					</select>
				}
			/>
			<SettingsRow
				label="Chrome font size"
				help="Tabs, panes and dialogs."
				control={
					<Stepper
						name="chrome font size"
						value={chromeFontSize}
						min={chromeFontMin}
						max={chromeFontMax}
						onChange={onChromeFontSize}
					/>
				}
			/>
			<SettingsRow
				label="Terminal font size"
				help="Harness terminals only."
				control={
					<Stepper
						name="terminal font size"
						value={fontSize}
						min={fontMin}
						max={fontMax}
						onChange={onFontSize}
					/>
				}
			/>
		</SettingsCard>
		<SettingsCard heading="Terminal">
			<SettingsRow
				label="Copy on select"
				switchId="sk-copy-on-select"
				help="Copy selected terminal text to the clipboard."
				control={
					<SettingsSwitch id="sk-copy-on-select" checked={copyOnSelect} onChange={onCopyOnSelect} />
				}
			/>
		</SettingsCard>
	</>
);
