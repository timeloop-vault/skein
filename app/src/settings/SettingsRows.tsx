// The shared Settings page pieces (#1037): page header, card and row, from the
// accepted mockup (docs/explainers/settings-redesign.html). Sizes live in
// SettingsScale.css / SettingsRows.css.

import type { ReactNode } from "react";
import "./SettingsScale.css";
import "./SettingsRows.css";
import { switchLabelId } from "./switchLabel.ts";

export interface SettingsPageHeaderProps {
	title: string;
	/** Host chip beside the title (daemon pages). */
	host?: ReactNode;
	/** One line under the title. */
	description?: ReactNode;
}

export function SettingsPageHeader({ title, host, description }: SettingsPageHeaderProps) {
	return (
		<header className="set-page-head">
			<h3 className="set-page-title">
				{title}
				{host ? <span className="set-host-chip">{host}</span> : null}
			</h3>
			{description ? <p className="set-page-desc">{description}</p> : null}
		</header>
	);
}

export interface SettingsCardProps {
	heading?: ReactNode;
	/** Control at the right end of the heading (a group switch). */
	headingControl?: ReactNode;
	/** With `headingControl`: the id of the SettingsSwitch in it. The heading
	 * names the switch (aria-labelledby) but is not a `<label>`: clicking it
	 * toggles nothing. */
	headingSwitchId?: string;
	children: ReactNode;
}

export function SettingsCard({
	heading,
	headingControl,
	headingSwitchId,
	children,
}: SettingsCardProps) {
	if (heading && headingControl) {
		return (
			<section className="set-card">
				<h4 className="set-card-heading set-card-heading-split">
					<span id={headingSwitchId ? switchLabelId(headingSwitchId) : undefined}>{heading}</span>
					{headingControl}
				</h4>
				{children}
			</section>
		);
	}
	return (
		<section className="set-card">
			{heading ? <h4 className="set-card-heading">{heading}</h4> : null}
			{children}
		</section>
	);
}

export interface SettingsRowProps {
	/** Absent for a row that is only a note. */
	label?: ReactNode;
	help?: ReactNode;
	/** Right-aligned control (below the label when `wide`). */
	control: ReactNode;
	/** A text input's or select's element id: the label then becomes a `<label for>`. */
	htmlFor?: string;
	/** The id of the SettingsSwitch in `control`. The label is a plain span that
	 * names the switch (aria-labelledby), so clicking it toggles nothing. */
	switchId?: string;
	/** Full-width control under the label (text inputs, lists). */
	wide?: boolean;
	/** Id for the label element, for `aria-labelledby` on a control group.
	 * Ignored with `switchId`, which fixes the id (`switchLabelId`). */
	labelId?: string;
}

export function SettingsRow({
	label,
	help,
	control,
	htmlFor,
	switchId,
	wide,
	labelId,
}: SettingsRowProps) {
	return (
		<div className={wide ? "set-row set-row-wide" : "set-row"}>
			<div className="set-row-text">
				{!label ? null : htmlFor && !switchId ? (
					<label className="set-row-label" htmlFor={htmlFor} id={labelId}>
						{label}
					</label>
				) : (
					<span className="set-row-label" id={switchId ? switchLabelId(switchId) : labelId}>
						{label}
					</span>
				)}
				{help ? <span className="set-row-help">{help}</span> : null}
			</div>
			<div className="set-row-control">{control}</div>
		</div>
	);
}
