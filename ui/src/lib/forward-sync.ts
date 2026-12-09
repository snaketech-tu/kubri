/**
 * A favorites file imported again, as a team keeps it in git: what it adds, changes and no
 * longer has, compared with the favorites kept, so the differences can be reviewed and applied.
 */
import type { FavoriteForward, ObjectRef } from './api';
import { sameResource } from './state/model';

/** A favorite as a file states it, after its target and port were checked against the cluster. */
export interface FileFavorite {
	target: ObjectRef;
	remotePort: number;
	name: string;
	/** Null where the file leaves it out: the kept favorite keeps its own. */
	localPort: number | null;
	address: string;
	/** Null where the file leaves it out: the kept favorite keeps its own. */
	startOnConnect: boolean | null;
	group: string;
	env: string;
}

/** The fields an import can change on a favorite kept already. */
export type SyncField = 'name' | 'localPort' | 'address' | 'startOnConnect' | 'group' | 'env';

const FIELDS: SyncField[] = ['name', 'localPort', 'address', 'startOnConnect', 'group', 'env'];

/** Whether two favorites forward to the same target and port, whatever their local port. */
export function sameForward(a: { target: ObjectRef; remotePort: number }, b: { target: ObjectRef; remotePort: number }): boolean {
	return (
		sameResource(a.target.resource, b.target.resource) &&
		(a.target.namespace ?? null) === (b.target.namespace ?? null) &&
		a.target.name === b.target.name &&
		a.remotePort === b.remotePort
	);
}

/**
 * A kept favorite as the file has it, and the fields that changed. The file is the truth for
 * the name, address, stack and variable name; a local port or start on connect it leaves out
 * stays as it was.
 */
export function synced(kept: FavoriteForward, file: FileFavorite): { favorite: FavoriteForward; changed: SyncField[] } {
	const favorite: FavoriteForward = {
		...kept,
		name: file.name,
		localPort: file.localPort ?? kept.localPort,
		address: file.address,
		startOnConnect: file.startOnConnect ?? kept.startOnConnect,
		group: file.group || undefined,
		env: file.env || undefined
	};
	const changed = FIELDS.filter((field) => (favorite[field] ?? '') !== (kept[field] ?? ''));
	return { favorite, changed };
}

/** The kept favorites a file no longer has. */
export function missingFrom(kept: FavoriteForward[], file: FileFavorite[]): FavoriteForward[] {
	return kept.filter((k) => !file.some((f) => sameForward(k, f)));
}

/**
 * Whether a favorite the file no longer has is removed unless unchecked: only one in a stack
 * the file has, as a file kept for some stacks leaves the other favorites alone.
 */
export function removedByDefault(favorite: FavoriteForward, file: FileFavorite[]): boolean {
	return !!favorite.group && file.some((f) => f.group === favorite.group);
}

/** Whether two favorites are the same one: the same target, port and local port. */
function sameKept(a: FavoriteForward, b: FavoriteForward): boolean {
	return sameForward(a, b) && a.localPort === b.localPort;
}

/**
 * The favorites after an import is applied: the changed ones in their place, the removed
 * ones gone and the added ones after the rest.
 */
export function appliedSync(
	kept: FavoriteForward[],
	{ changed, removed, added }: { changed: [FavoriteForward, FavoriteForward][]; removed: FavoriteForward[]; added: FavoriteForward[] }
): FavoriteForward[] {
	return [
		...kept.filter((f) => !removed.some((r) => sameKept(r, f))).map((f) => changed.find(([old]) => sameKept(old, f))?.[1] ?? f),
		...added
	];
}
