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
	/** Null where the file leaves it out: the kept favorite keeps its own. */
	scheme: string | null;
	/** Null where the file leaves it out: the kept favorite keeps its own. */
	path: string | null;
}

/** The fields an import can change on a favorite kept already. */
export type SyncField = 'name' | 'localPort' | 'address' | 'startOnConnect' | 'group' | 'env' | 'scheme' | 'path';

const FIELDS: SyncField[] = ['name', 'localPort', 'address', 'startOnConnect', 'group', 'env', 'scheme', 'path'];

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
 * the name, address, stack and variable name; a local port, start on connect, scheme or path
 * it leaves out stays as it was.
 */
export function synced(kept: FavoriteForward, file: FileFavorite): { favorite: FavoriteForward; changed: SyncField[] } {
	const favorite: FavoriteForward = {
		...kept,
		name: file.name,
		localPort: file.localPort ?? kept.localPort,
		address: file.address,
		startOnConnect: file.startOnConnect ?? kept.startOnConnect,
		group: file.group || undefined,
		env: file.env || undefined,
		scheme: file.scheme === null ? kept.scheme : file.scheme || undefined,
		path: file.path === null ? kept.path : file.path || undefined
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

/** A row of an import, as far as giving it a local port goes. */
export interface PortRow {
	/** Why it cannot be kept: no such object or port. */
	problem: string | null;
	/** A favorite with this target and port is kept already, as the file has it. */
	kept: boolean;
	/** Checked to keep. */
	keep: boolean;
	/** The favorite kept already that it changes. */
	old: FavoriteForward | null;
}

/** Whether a row can be kept at all. */
export const usableRow = (r: PortRow) => !r.problem && !r.kept;

/**
 * The rows that get a local port, and the local ports of kept favorites they must leave alone:
 * all but those of favorites the import changes or removes. A row left unchecked changes
 * nothing, so it gets no port and its favorite keeps its own.
 */
export function portPlan<R extends PortRow>(rows: R[], kept: FavoriteForward[], removed: FavoriteForward[]): { planned: R[]; taken: number[] } {
	const planned = rows.filter((r) => usableRow(r) && r.keep);
	const leaving = [...planned.flatMap((r) => (r.old ? [r.old] : [])), ...removed];
	return { planned, taken: kept.filter((f) => !leaving.some((l) => sameKept(l, f))).map((f) => f.localPort) };
}
