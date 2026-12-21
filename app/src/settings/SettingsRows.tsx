// The shared Settings page pieces (#1037): page header, card and row, from the
// accepted mockup (docs/explainers/settings-redesign.html). Sizes live in
// SettingsScale.css / SettingsRows.css.

import type { ReactNode } from "react";
import "./SettingsScale.css";
import "./SettingsRows.css";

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
	/** With `headingControl`: the control's id, making the heading its label. */
	headingFor?: string;
	children: ReactNode;
}

export function SettingsCard({ heading, headingControl, headingFor, children }: SettingsCardProps) {
	if (heading && headingControl) {
		return (
			<section className="set-card">
				<h4 className="set-card-heading set-card-heading-split">
					{headingFor ? <label htmlFor={headingFor}>{heading}</label> : <span>{heading}</span>}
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
	label: ReactNode;
	help?: ReactNode;
	/** Right-aligned control (below the label when `wide`). */
	control: ReactNode;
	/** The control's element id: the label then becomes a `<label for>`. */
	htmlFor?: string;
	/** Full-width control under the label (text inputs, lists). */
	wide?: boolean;
	/** Id for the label element, for `aria-labelledby` on a control group. */
	labelId?: string;
}

export function SettingsRow({ label, help, control, htmlFor, wide, labelId }: SettingsRowProps) {
	return (
		<div className={wide ? "set-row set-row-wide" : "set-row"}>
			<div className="set-row-text">
				{htmlFor ? (
					<label className="set-row-label" htmlFor={htmlFor} id={labelId}>
						{label}
					</label>
				) : (
					<span className="set-row-label" id={labelId}>
						{label}
					</span>
				)}
				{help ? <span className="set-row-help">{help}</span> : null}
			</div>
			<div className="set-row-control">{control}</div>
		</div>
	);
}
