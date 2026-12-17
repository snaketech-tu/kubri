import type { FleetCluster, Health, KubeconfigFile } from './api';
import { fleetState, serverHost } from './fleet';
import { t } from './i18n';
import { store, stored } from './storage';

/** Where a context stands on the Clusters page; the pills above the cards filter by it. */
export type FleetCategory = 'ok' | 'limited' | 'warning' | 'failed' | 'unreachable' | 'signIn' | 'notChecked' | 'checking';
export type FleetFilter = 'all' | Exclude<FleetCategory, 'checking'>;

export const FLEET_SORTS = ['name', 'problems', 'production', 'cpu', 'memory'] as const;
export type FleetSort = (typeof FLEET_SORTS)[number];
export type FleetLayout = 'cards' | 'table';

/** One context as the page shows it. */
export interface FleetEntry {
	name: string;
	/** The display name set in Kubri, or the context's name. */
	title: string;
	label: string;
	production: boolean;
	/** The last check, null before the first. */
	cluster: FleetCluster | null;
	/** Why the context could not be asked at all, such as a broken kubeconfig. */
	failed: string | null;
	/** Checked only when asked. */
	manual: boolean;
	/** A check of it runs, or the running round is still to ask it. */
	checking: boolean;
	/** The API server as the kubeconfig names it, known before any check. */
	server: string | null;
}

/** Where `entry` stands. */
export function categoryOf(entry: FleetEntry): FleetCategory {
	const c = entry.cluster;
	if (entry.failed) return 'unreachable';
	if (!c) return entry.checking ? 'checking' : 'notChecked';
	if (!c.version) return c.problem === 'signIn' ? 'signIn' : 'unreachable';
	const state = fleetState(c);
	if (state.limited) return 'limited';
	return state.health ?? 'checking';
}

/** The health icon for a category; null while it is not known yet. */
export function healthOf(category: FleetCategory): Health | null {
	switch (category) {
		case 'ok':
		case 'warning':
		case 'failed':
			return category;
		case 'unreachable':
		case 'signIn':
			return 'failed';
		case 'limited':
		case 'notChecked':
		case 'checking':
			return null;
	}
}

/** Why the API server did not answer, in a few words. */
function problemText(cluster: FleetCluster): string {
	switch (cluster.problem) {
		case 'signIn':
			return t('Sign-in needed');
		case 'timedOut':
			return t('Timed out');
		case 'kubeconfig':
			return t('Kubeconfig problem');
		case 'unreachable':
		case undefined:
			return t('Unreachable');
	}
}

/** The line under a context's name: `Healthy`, `2 pods failing`, `Sign-in needed`. */
export function summaryOf(entry: FleetEntry): string {
	const c = entry.cluster;
	if (entry.failed) return t('Could not be checked');
	if (!c) return entry.checking ? t('Checking…') : entry.manual ? t('Not checked automatically') : t('Not checked');
	if (!c.version) return problemText(c);
	return fleetState(c).summary;
}

/** The share of CPU or memory that pods reserve, or null when unknown. */
export function shareOf(cluster: FleetCluster | null, resource: 'cpu' | 'memory'): number | null {
	const pair = cluster?.[resource];
	if (!pair) return null;
	const [reserved, capacity] = pair;
	return capacity > 0 ? reserved / capacity : null;
}

/** Problems first: failing workloads, then clusters that do not answer, then warnings, then limited access. */
const RANK: Record<FleetCategory, number> = {
	failed: 0,
	signIn: 1,
	unreachable: 1,
	warning: 2,
	limited: 3,
	checking: 4,
	notChecked: 4,
	ok: 5
};

const byTitle = (a: FleetEntry, b: FleetEntry) => a.title.localeCompare(b.title, undefined, { numeric: true, sensitivity: 'base' });
const byRank = (a: FleetEntry, b: FleetEntry) => RANK[categoryOf(a)] - RANK[categoryOf(b)];
/** Fuller first; unknown last. */
const byShare = (resource: 'cpu' | 'memory') => (a: FleetEntry, b: FleetEntry) =>
	(shareOf(b.cluster, resource) ?? -1) - (shareOf(a.cluster, resource) ?? -1);

const COMPARE: Record<FleetSort, (a: FleetEntry, b: FleetEntry) => number> = {
	name: () => 0,
	problems: byRank,
	production: (a, b) => Number(b.production) - Number(a.production) || byRank(a, b),
	cpu: byShare('cpu'),
	memory: byShare('memory')
};

/** The entries in the order of `sort`, by name where they are equal. */
export function sortEntries(entries: FleetEntry[], sort: FleetSort): FleetEntry[] {
	return [...entries].sort((a, b) => COMPARE[sort](a, b) || byTitle(a, b));
}

/** Whether `entry` matches the search: its name, display name, label or API server. */
export function matchesQuery(entry: FleetEntry, query: string): boolean {
	const q = query.trim().toLowerCase();
	if (!q) return true;
	const host = serverHost(entry.cluster?.server ?? entry.server);
	return [entry.name, entry.title, entry.label, host].some((text) => text.toLowerCase().includes(q));
}

/** The entries the search and the chosen pill leave. */
export function filterEntries(entries: FleetEntry[], filter: FleetFilter, query: string): FleetEntry[] {
	return entries.filter((e) => (filter === 'all' || categoryOf(e) === filter) && matchesQuery(e, query));
}

/** How many contexts stand where, for the pills. */
export function tallyOf(entries: FleetEntry[]): Record<FleetCategory, number> {
	const tally: Record<FleetCategory, number> = { ok: 0, limited: 0, warning: 0, failed: 0, unreachable: 0, signIn: 0, notChecked: 0, checking: 0 };
	for (const entry of entries) tally[categoryOf(entry)]++;
	return tally;
}

export interface FleetGroup {
	/** The label; empty for the contexts without one. */
	label: string;
	entries: FleetEntry[];
}

/** The entries by label, labels in alphabetical order and those without one last. */
export function groupEntries(entries: FleetEntry[]): FleetGroup[] {
	const groups = new Map<string, FleetEntry[]>();
	for (const entry of entries) {
		const list = groups.get(entry.label) ?? [];
		list.push(entry);
		groups.set(entry.label, list);
	}
	return [...groups.entries()]
		.map(([label, list]) => ({ label, entries: list }))
		.sort((a, b) => Number(!a.label) - Number(!b.label) || a.label.localeCompare(b.label));
}

/** The kubeconfig file each context comes from: the first file that has it, as kubectl merges them. */
export function sourcesOf(files: KubeconfigFile[]): Record<string, string> {
	const sources: Record<string, string> = {};
	for (const file of files) {
		for (const name of file.contexts) {
			if (!file.shadowed.includes(name)) sources[name] ??= file.path;
		}
	}
	return sources;
}

/** The page's own choices: layout, order and grouping, kept in the browser. */
export interface FleetPrefs {
	layout: FleetLayout;
	sort: FleetSort;
	group: boolean;
}

const PREFS_KEY = 'kubri.clusters';

export function loadFleetPrefs(): FleetPrefs {
	let saved: Partial<FleetPrefs> = {};
	try {
		saved = JSON.parse(stored(PREFS_KEY) ?? '{}') as Partial<FleetPrefs>;
	} catch {
		// A broken value starts over.
	}
	return {
		layout: saved.layout === 'table' ? 'table' : 'cards',
		sort: FLEET_SORTS.find((s) => s === saved.sort) ?? 'name',
		group: saved.group === true
	};
}

export function saveFleetPrefs(prefs: FleetPrefs) {
	store(PREFS_KEY, JSON.stringify(prefs));
}
