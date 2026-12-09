/**
 * Favorite port-forwards in lists: grouped by stack, the others by namespace, with the local
 * ports two of them share and a filter.
 */
import type { FavoriteForward } from './api';
import { byNamespace } from './state/favorites.svelte';

/** A group of favorites in lists: a stack, or the favorites of a namespace that are in none. */
export interface FavoriteGroup {
	/** Tells groups apart, also a stack from a namespace of the same name. */
	key: string;
	/** The stack's name, or null for the favorites of a namespace in no stack. */
	stack: string | null;
	namespace: string;
	favorites: FavoriteForward[];
}

/**
 * Favorites by stack, in the order of each stack's first favorite, then those in no stack by
 * namespace, the same way.
 */
export function byStack(favorites: FavoriteForward[]): FavoriteGroup[] {
	const stacks = new Map<string, FavoriteForward[]>();
	for (const f of favorites) {
		if (f.group) stacks.set(f.group, [...(stacks.get(f.group) ?? []), f]);
	}
	return [
		...[...stacks].map(([stack, list]) => ({ key: `stack/${stack}`, stack, namespace: '', favorites: list })),
		...byNamespace(favorites.filter((f) => !f.group)).map((g) => ({ key: `namespace/${g.namespace}`, stack: null, ...g }))
	];
}

/** The names of the stacks, in the order of their first favorite. */
export function stackNames(favorites: FavoriteForward[]): string[] {
	return [...new Set(favorites.flatMap((f) => (f.group ? [f.group] : [])))];
}

/** The local ports more than one favorite listens on: only one of them can run at a time. */
export function sharedPorts(favorites: FavoriteForward[]): Set<number> {
	const seen = new Set<number>();
	const shared = new Set<number>();
	for (const f of favorites) {
		if (seen.has(f.localPort)) shared.add(f.localPort);
		seen.add(f.localPort);
	}
	return shared;
}

/** Whether every word of a filter is in one of `texts`, whatever the case. */
export function matchesFilter(filter: string, texts: (string | number | null | undefined)[]): boolean {
	const words = filter.toLowerCase().split(/\s+/).filter(Boolean);
	const said = texts
		.filter((x) => x !== null && x !== undefined && x !== '')
		.join(' ')
		.toLowerCase();
	return words.every((w) => said.includes(w));
}

/** Whether a favorite matches a filter: by name, stack, target, namespace or port. */
export function favoriteMatches(f: FavoriteForward, filter: string): boolean {
	return matchesFilter(filter, [f.name, f.group, f.env, f.target.resource.plural, f.target.name, f.target.namespace, f.localPort, f.remotePort]);
}
