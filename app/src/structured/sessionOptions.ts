// Pure helpers over the session's config options (#947): the full list the
// daemon streams as `config_option_update`, and the shape a picker renders.

import type { OptionDropped } from "./skeinTags.ts";
import type { ConfigOption } from "./types.ts";

export const MODE_OPTION_ID = "mode";
export const MODEL_OPTION_ID = "model";

/** The mode value that skips permission dialogs; the picker marks it. */
const WARN_MODE_VALUE = "bypassPermissions";

export interface PickerItem {
	value: string;
	name: string;
	description?: string;
	current: boolean;
	warn: boolean;
}

export interface PickerModel {
	id: string;
	/** The current value's name, or the raw current value when it is not listed. */
	label: string;
	current: string;
	items: PickerItem[];
}

/** Patch the "mode" entry's current value; the same list when there is none. */
export function applyCurrentMode(options: ConfigOption[], modeId: string): ConfigOption[] {
	if (!options.some((o) => o.id === MODE_OPTION_ID)) return options;
	return options.map((o) => (o.id === MODE_OPTION_ID ? { ...o, currentValue: modeId } : o));
}

/** The mode entry's current value, when the list has one. */
export function modeValue(options: ConfigOption[]): string | undefined {
	return options.find((o) => o.id === MODE_OPTION_ID)?.currentValue;
}

export function optionById(options: ConfigOption[], id: string): ConfigOption | undefined {
	return options.find((o) => o.id === id);
}

/** The notice for a saved option the adapter no longer accepts (#963), with
 *  display names where the list has them. */
export function droppedOptionText(notice: OptionDropped, options: ConfigOption[]): string {
	const option = optionById(options, notice.configId);
	const label = option?.name.toLowerCase() ?? notice.configId;
	const name = (value: string) => option?.options.find((v) => v.value === value)?.name ?? value;
	const using = notice.current === undefined ? "the default" : name(notice.current);
	return `Saved ${label} ${name(notice.value)} is no longer available. Using ${using}.`;
}

/** What a picker for option `id` shows; null when absent or without values. */
export function pickerModel(options: ConfigOption[], id: string): PickerModel | null {
	const option = optionById(options, id);
	if (!option || option.options.length === 0) return null;
	const items = option.options.map(
		(v): PickerItem => ({
			value: v.value,
			name: v.name,
			...(v.description !== undefined ? { description: v.description } : {}),
			current: v.value === option.currentValue,
			warn: id === MODE_OPTION_ID && v.value === WARN_MODE_VALUE,
		}),
	);
	const label = items.find((i) => i.current)?.name ?? option.currentValue;
	return { id, label, current: option.currentValue, items };
}
