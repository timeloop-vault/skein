// A header picker for one session config option (#947): a button showing the
// current value, a menu of every value. A pick asks the daemon; the shown
// value changes only when the adapter's confirmation arrives in `model`.

import { useEffect, useRef, useState } from "react";
import type { HarnessKey } from "../daemonKeys.ts";
import { setStructuredConfigOption } from "./api.ts";
import "./OptionPicker.css";
import {
	IDLE,
	menuAlign,
	moveIndex,
	pickDone,
	pickFailed,
	reconcile,
	shouldRequest,
	startPick,
} from "./pickState.ts";
import type { PickerModel } from "./sessionOptions.ts";

interface Props {
	harness: HarnessKey;
	/** What the picker is for, used in labels and the empty title. */
	name: string;
	/** Null when the session has not reported this option. */
	model: PickerModel | null;
}

/** The menu's min-width in OptionPicker.css. */
const MENU_WIDTH = 300;

const errText = (e: unknown) => (e instanceof Error ? e.message : String(e));

export const OptionPicker = ({ harness, name, model }: Props) => {
	const [open, setOpen] = useState(false);
	const [active, setActive] = useState(-1);
	const [pick, setPick] = useState(IDLE);
	const [align, setAlign] = useState<"left" | "right">("left");
	const root = useRef<HTMLSpanElement>(null);
	const current = model?.current ?? null;
	const items = model?.items ?? [];

	// A new current value (the adapter confirmed something) clears an old error.
	useEffect(() => setPick((p) => reconcile(p, current)), [current]);

	const close = () => setOpen(false);
	const choose = (value: string) => {
		close();
		if (!model || !shouldRequest(model.current, value)) return;
		setPick(startPick(value));
		const at = model.current;
		setStructuredConfigOption(harness, model.id, value)
			.then(() => setPick((p) => pickDone(p, value)))
			.catch((e: unknown) => setPick((p) => pickFailed(p, value, at, errText(e))));
	};

	// Capture phase, so Escape and the arrows never reach the prompt box.
	useEffect(() => {
		if (!open) return;
		const onDown = (e: MouseEvent) => {
			if (root.current && !root.current.contains(e.target as Node)) close();
		};
		const onKey = (e: KeyboardEvent) => {
			const stop = () => {
				e.preventDefault();
				e.stopPropagation();
			};
			if (e.key === "Escape") {
				stop();
				close();
			} else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
				stop();
				setActive((i) => moveIndex(i, e.key === "ArrowDown" ? 1 : -1, items.length));
			} else if (e.key === "Enter") {
				const item = items[active];
				if (item) {
					stop();
					choose(item.value);
				}
			}
		};
		document.addEventListener("mousedown", onDown);
		document.addEventListener("keydown", onKey, true);
		return () => {
			document.removeEventListener("mousedown", onDown);
			document.removeEventListener("keydown", onKey, true);
		};
	});

	if (!model) {
		return (
			<button
				type="button"
				className="sv-hbtn"
				disabled
				title="Available once the session is running"
			>
				{name} <span className="sv-hcaret">▾</span>
			</button>
		);
	}

	const pending = pick.kind === "pending";
	const warn = items.some((i) => i.current && i.warn);
	const toggle = () => {
		if (!open) {
			setActive(items.findIndex((i) => i.current));
			const btn = root.current?.getBoundingClientRect();
			const bar = root.current?.closest(".sv-hbar")?.getBoundingClientRect();
			if (btn && bar) setAlign(menuAlign(btn, bar, MENU_WIDTH));
		}
		setOpen((o) => !o);
	};

	return (
		<span className="sv-menu sv-picker" ref={root}>
			<button
				type="button"
				className={`sv-hbtn${open ? " open" : ""}${warn ? " warn" : ""}`}
				disabled={pending}
				aria-busy={pending}
				aria-haspopup="menu"
				aria-expanded={open}
				title={pending ? "Changing…" : `Change ${name} (${model.label})`}
				onClick={toggle}
			>
				<span className="sv-hlabel">{model.label}</span>
				<span className="sv-hcaret">▾</span>
			</button>
			{open ? (
				<div className={`sv-pop ${align} sv-list`} role="menu" aria-label={name}>
					{items.map((item, i) => (
						<button
							key={`${i}:${item.value}`}
							type="button"
							role="menuitemradio"
							aria-checked={item.current}
							className={`sv-li${item.current ? " cur" : ""}${i === active ? " active" : ""}`}
							onMouseEnter={() => setActive(i)}
							onClick={() => choose(item.value)}
						>
							<span className="sv-li-mark">{item.current ? "●" : ""}</span>
							<span className="sv-li-body">
								<span className={`sv-li-name${item.warn ? " warn" : ""}`}>{item.name}</span>
								{item.description ? <span className="sv-li-desc">{item.description}</span> : null}
							</span>
						</button>
					))}
				</div>
			) : null}
			{pick.kind === "error" ? (
				<span className="sv-pick-err" role="alert" title={pick.message}>
					Could not change {name}: {pick.message}
				</span>
			) : null}
		</span>
	);
};
