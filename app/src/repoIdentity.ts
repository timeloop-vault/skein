// #418: is the repo at a room's path still the repo the room was made for?
// Pure decision logic, mirroring the Rust side; useRoomsStore.ts does the IO.

import type { RepoIdentity } from "./types.ts";

export type IdentityCheck = "same" | "mismatch" | "unknown";

/** Wire shape of the `git_repo_identity` command. */
export interface RepoIdentityDto {
	rootCommits: string[];
	originUrl?: string | null;
	/** Roots are a graft boundary: empty roots then mean "cannot tell". */
	shallow?: boolean;
}

export function identityFromDto(dto: RepoIdentityDto): RepoIdentity {
	return dto.originUrl
		? { rootCommits: dto.rootCommits, originUrl: dto.originUrl }
		: { rootCommits: dto.rootCommits };
}

/** Unknown never blocks: only positive evidence of a different repo is a mismatch.
 *  A repo with no commits cannot be the one whose history was recorded, so it is
 *  a mismatch; only a shallow repo (roots unreliable) stays unknown. */
export function compareIdentity(
	stored: RepoIdentity | undefined,
	folder: { exists: boolean; identity: RepoIdentity | null; shallow?: boolean },
): IdentityCheck {
	if (!stored || stored.rootCommits.length === 0) return "unknown";
	if (!folder.exists) return "unknown";
	if (folder.identity === null) return "mismatch";
	if (folder.shallow) return "unknown";
	if (folder.identity.rootCommits.length === 0) return "mismatch";
	const have = new Set(stored.rootCommits);
	return folder.identity.rootCommits.some((c) => have.has(c)) ? "same" : "mismatch";
}

/** Whether an identity is worth storing (a repo with at least one root commit). */
export function isStorable(identity: RepoIdentity | null): identity is RepoIdentity {
	return identity !== null && identity.rootCommits.length > 0;
}

/** The repoRoot to store after a re-derive: only a verified-same repo may
 *  change it; a room with none keeps the plain fill. */
export function nextRepoRoot(
	current: string | undefined,
	derived: string | undefined,
	check: IdentityCheck,
): string | undefined {
	if (!derived) return current;
	if (!current) return derived;
	return check === "same" ? derived : current;
}

/** The `patchRoom` fields a repo-metadata sync writes (#76, #418, #758):
 *  `repoRoot` only when the re-derive yields a different one, `repoIdentity`
 *  only when the room had none and one was probed. Evaluated against the
 *  CURRENT room; empty means nothing to send. Never clears anything. */
export function repoMetaFields(
	current: { repoRoot?: string | undefined; repoIdentity?: RepoIdentity | undefined },
	derived: string | undefined,
	fillIdentity: RepoIdentity | undefined,
	check: IdentityCheck,
): { repoRoot?: string; repoIdentity?: RepoIdentity } {
	if (check === "mismatch") return {};
	const root = nextRepoRoot(current.repoRoot, derived, check);
	return {
		...(root && root !== current.repoRoot ? { repoRoot: root } : {}),
		...(!current.repoIdentity && fillIdentity ? { repoIdentity: fillIdentity } : {}),
	};
}
