// The sign-off requirement settings: which project a room belongs to, the
// project list of the Review page and the patches its controls save. Pure.
// The key rule is the daemon's too; change both together.

import type { DaemonId } from "../daemonKeys.ts";
import { defaultRoomName } from "../roomName.ts";
import type { ProjectSettings, Room, SpawnSettings } from "../types.ts";

type ProjectRoom = Pick<Room, "repoIdentity" | "repoRoot" | "cwd">;

const ROOT = "root:";
const PATH = "path:";

/** The `projects` keys of a room's project: one per root commit of its repo,
 *  else its folder's path. Empty = the room has no project. */
export const signoffProjectKeys = (room: ProjectRoom): string[] => {
	const roots = room.repoIdentity?.rootCommits ?? [];
	if (roots.length > 0) return roots.map((sha) => `${ROOT}${sha}`);
	const path = pathKey(room);
	return path ? [path] : [];
};

/** A missing `signoffRequired` (an older daemon) means required. */
export const signoffDefault = (settings: Pick<SpawnSettings, "signoffRequired">): boolean =>
	settings.signoffRequired ?? true;

/** A daemon that stores the setting always sends it; an older one drops it. */
export const signoffSupported = (settings: Pick<SpawnSettings, "signoffRequired">): boolean =>
	settings.signoffRequired !== undefined;

export type SignoffChoice = "default" | "on" | "off";

export interface SignoffProject {
	/** Every `projects` key a choice for this row is written under. */
	keys: string[];
	/** `path:` keys of its identified rooms that no other row owns: an "on"
	 *  there belongs to this row, and any choice for the row removes it. */
	pathKeys?: string[];
	name: string;
	/** What the choice covers: folder paths, or a leftover's path or commit. */
	paths: string[];
	/** Saved as the entry's `name`; absent keeps the stored one. */
	storeName?: string;
	choice: SignoffChoice;
	/** No room of this daemon has the project; only its override is left. */
	stale: boolean;
}

const pathKey = (room: ProjectRoom): string | null => {
	const path = room.repoRoot || room.cwd;
	return path ? `${PATH}${path}` : null;
};

/** Keys that disagree read as "on", as in the daemon. */
const choiceOf = (
	projects: SpawnSettings["projects"],
	keys: string[],
	onByPath = false,
): SignoffChoice => {
	const values = keys.map((k) => projects?.[k]?.signoffRequired);
	if (onByPath || values.includes(true)) return "on";
	return values.includes(false) ? "off" : "default";
};

interface Group {
	keys: Set<string>;
	rooms: ProjectRoom[];
}

/** Rooms whose key sets intersect, directly or through another room. */
const groupRooms = (rooms: readonly ProjectRoom[]): Group[] => {
	let groups: Group[] = [];
	for (const room of rooms) {
		const keys = signoffProjectKeys(room);
		if (keys.length === 0) continue;
		const hit = groups.filter((g) => keys.some((k) => g.keys.has(k)));
		const merged: Group = {
			keys: new Set([...hit.flatMap((g) => [...g.keys]), ...keys]),
			rooms: [...hit.flatMap((g) => g.rooms), room],
		};
		groups = [...groups.filter((g) => !hit.includes(g)), merged];
	}
	return groups;
};

const distinct = (values: (string | undefined)[]): string[] =>
	[...new Set(values.filter((v): v is string => !!v))].sort((a, b) => a.localeCompare(b));

/** How a key with nothing else known about it reads. */
const describeKey = (key: string): string =>
	key.startsWith(ROOT)
		? `commit ${key.slice(ROOT.length, ROOT.length + 7)}`
		: key.slice(PATH.length);

const roomProject = (
	group: Group,
	projects: SpawnSettings["projects"],
	otherKeys: ReadonlySet<string>,
): SignoffProject => {
	const keys = [...group.keys].sort();
	const paths = distinct(group.rooms.map((r) => r.repoRoot || r.cwd));
	const identified = keys.some((k) => k.startsWith(ROOT));
	const folders = identified ? distinct(group.rooms.map((r) => pathKey(r) ?? undefined)) : [];
	const pathKeys = folders.filter((k) => !otherKeys.has(k));
	// A path "on" speaks for the row only when it covers every folder.
	const onByPath =
		folders.length > 0 && folders.every((k) => projects?.[k]?.signoffRequired === true);
	const folder = distinct(group.rooms.map((r) => r.repoRoot))[0] ?? paths[0];
	const name = folder === undefined ? undefined : defaultRoomName(folder);
	return {
		keys,
		...(pathKeys.length === 0 ? {} : { pathKeys }),
		name: name ?? describeKey(keys[0] ?? ""),
		paths,
		...(name === undefined ? {} : { storeName: name }),
		choice: choiceOf(projects, keys, onByPath),
		stale: false,
	};
};

const leftover = (key: string, projects: SpawnSettings["projects"]): SignoffProject => {
	const what = describeKey(key);
	const fallback = key.startsWith(PATH) ? defaultRoomName(what) : what;
	return {
		keys: [key],
		name: projects?.[key]?.name || fallback,
		paths: [what],
		choice: choiceOf(projects, [key]),
		stale: true,
	};
};

/** One row per project of `daemon`'s rooms, plus one per stored override key
 *  no room has, sorted by name, then path. */
export const signoffProjects = (
	rooms: readonly (ProjectRoom & Pick<Room, "daemon">)[],
	daemon: DaemonId | null,
	projects: SpawnSettings["projects"],
): SignoffProject[] => {
	const groups = groupRooms(rooms.filter((r) => r.daemon === daemon));
	// Groups never share a key, so another group's key is never a row's own.
	const owned = new Set(groups.flatMap((g) => [...g.keys]));
	const rows = groups.map((g) => roomProject(g, projects, owned));
	const used = new Set([
		...owned,
		...rows.flatMap((r) => r.pathKeys ?? []).filter((k) => projects?.[k]?.signoffRequired === true),
	]);
	const stale = Object.entries(projects ?? {})
		.filter(([key, entry]) => entry.signoffRequired !== undefined && !used.has(key))
		.map(([key]) => leftover(key, projects));
	return [...rows, ...stale].sort(
		(a, b) => a.name.localeCompare(b.name) || (a.paths[0] ?? "").localeCompare(b.paths[0] ?? ""),
	);
};

/** A copy of `projects` with one row's choice set under all its keys, and
 *  `signoffRequired` removed from its path keys. An entry that loses it and
 *  has at most `name` left is deleted. */
export const withProjectSignoff = (
	projects: SpawnSettings["projects"],
	{ keys, pathKeys = [], storeName }: Pick<SignoffProject, "keys" | "pathKeys" | "storeName">,
	choice: SignoffChoice,
): Record<string, ProjectSettings> => {
	const next = { ...projects };
	const clear = (key: string): void => {
		const entry: ProjectSettings = { ...next[key] };
		delete entry.signoffRequired;
		if (Object.keys(entry).every((k) => k === "name")) delete next[key];
		else next[key] = entry;
	};
	for (const key of pathKeys) {
		if (next[key]?.signoffRequired !== undefined) clear(key);
	}
	for (const key of keys) {
		if (choice === "default") clear(key);
		else {
			next[key] = {
				...next[key],
				signoffRequired: choice === "on",
				...(storeName === undefined ? {} : { name: storeName }),
			};
		}
	}
	return next;
};
