import type { CaptureMode, DropReason } from "../types.ts";

export const CAPTURE_OPTIONS: { value: CaptureMode; label: string; desc: string }[] = [
	{
		value: "login-interactive",
		label: "Login + interactive shell",
		desc: "Sources your whole startup chain, like a new terminal window.",
	},
	{
		value: "login",
		label: "Login files only",
		desc: "Skips .zshrc and friends; use it if your interactive config is slow or fragile.",
	},
	{
		value: "none",
		label: "Don't ask a shell",
		desc: "Uses Skein's own launch environment plus your additions below.",
	},
];

export const PROBE_TONE: Record<string, "ok" | "warn" | "err" | "muted"> = {
	captured: "ok",
	pending: "muted",
	// A deliberate setting, not a failure — see ProbeFailure::Disabled.
	disabled: "muted",
	not_applicable: "muted",
	unsupported_shell: "warn",
	timeout: "err",
	spawn_failed: "err",
	no_payload: "warn",
};

export const DROP_REASON: Record<DropReason, string> = {
	unresolved: "unset variable",
	not_absolute: "not an absolute path",
	separator: "contains a path separator",
	missing: "directory not found",
	duplicate: "already on PATH",
};

export const SOURCE_LABEL: Record<string, string> = {
	added: "yours",
	shell: "shell",
	inherited: "inherited",
};
