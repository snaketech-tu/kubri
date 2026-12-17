import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { FleetCluster, KindPulse } from './api';
import {
	categoryOf,
	filterEntries,
	groupEntries,
	loadFleetPrefs,
	saveFleetPrefs,
	shareOf,
	sortEntries,
	sourcesOf,
	summaryOf,
	tallyOf,
	type FleetEntry
} from './fleet-view';

const kind = (k: string, ok: number, failed = 0, error: string | null = null): KindPulse => ({
	kind: k,
	resource: { group: '', version: 'v1', plural: `${k.toLowerCase()}s` },
	total: ok + failed,
	ok,
	warning: 0,
	failed,
	error
});

const cluster = (extra: Partial<FleetCluster> = {}): FleetCluster => ({
	context: 'x',
	server: 'https://10.0.0.1:6443',
	version: 'v1.31.2',
	error: null,
	millis: 40,
	kinds: [kind('Node', 3), kind('Pod', 10)],
	cpu: [1000, 4000],
	memory: [1, 2],
	...extra
});

const entry = (name: string, extra: Partial<FleetEntry> = {}): FleetEntry => ({
	name,
	title: name,
	label: '',
	production: false,
	cluster: cluster({ context: name }),
	failed: null,
	manual: false,
	checking: false,
	server: null,
	...extra
});

const healthy = entry('b-healthy');
const failing = entry('c-failing', { cluster: cluster({ kinds: [kind('Node', 3), kind('Pod', 8, 2)], cpu: [3000, 4000] }) });
const down = entry('a-down', { cluster: cluster({ version: null, error: 'timed out while connecting to the cluster', problem: 'timedOut', cpu: null, memory: null }) });
const signedOut = entry('d-signed-out', { cluster: cluster({ version: null, error: 'Unauthorized', problem: 'signIn', cpu: null, memory: null }) });
const waiting = entry('e-vpn', { cluster: null, manual: true, server: 'https://vpn.example:6443' });
const prod = entry('f-prod', { production: true, label: 'Production' });
const all = [healthy, failing, down, signedOut, waiting, prod];
const names = (list: FleetEntry[]) => list.map((e) => e.name);

describe('categoryOf and summaryOf', () => {
	it('tells a sign-in from a cluster that does not answer', () => {
		expect(categoryOf(signedOut)).toBe('signIn');
		expect(summaryOf(signedOut)).toBe('Sign-in needed');
		expect(categoryOf(down)).toBe('unreachable');
		expect(summaryOf(down)).toBe('Timed out');
	});

	it('leaves a context checked only when asked unchecked, and says so', () => {
		expect(categoryOf(waiting)).toBe('notChecked');
		expect(summaryOf(waiting)).toBe('Not checked automatically');
		expect(categoryOf({ ...waiting, checking: true })).toBe('checking');
		expect(summaryOf({ ...waiting, checking: true })).toBe('Checking…');
	});

	it('leaves a context no round asked, as after Cancel, not checked', () => {
		const skipped = { ...waiting, manual: false };
		expect(categoryOf(skipped)).toBe('notChecked');
		expect(summaryOf(skipped)).toBe('Not checked');
	});

	it('marks clusters with restricted listing permissions as limited access', () => {
		const forbidden = entry('rbac', { cluster: cluster({ forbidden: true, kinds: [kind('Node', 1), kind('Pod', 0, 0, 'forbidden')] }) });
		expect(summaryOf(forbidden)).toBe('Limited access');
		expect(categoryOf(forbidden)).toBe('limited');
	});

	it('counts a context that could not be asked as unreachable', () => {
		expect(categoryOf(entry('broken', { failed: 'invalid kubeconfig' }))).toBe('unreachable');
	});
});

describe('filterEntries', () => {
	it('keeps the category of the pill and what the search finds', () => {
		expect(names(filterEntries(all, 'signIn', ''))).toEqual(['d-signed-out']);
		expect(names(filterEntries(all, 'all', 'PROD'))).toEqual(['f-prod']);
		expect(names(filterEntries(all, 'all', '10.0.0.1'))).toHaveLength(5);
		// The one never checked matches by the API server its kubeconfig names.
		expect(names(filterEntries(all, 'all', 'vpn.example'))).toEqual(['e-vpn']);
		expect(names(filterEntries(all, 'ok', 'vpn'))).toEqual([]);
	});

	it('tallies every category', () => {
		expect(tallyOf(all)).toMatchObject({ ok: 2, failed: 1, unreachable: 1, signIn: 1, notChecked: 1 });
	});
});

describe('sortEntries', () => {
	it('puts problems first, then names', () => {
		const limited = entry('g-limited', { cluster: cluster({ kinds: [kind('Node', 0, 0, 'forbidden'), kind('Pod', 10)] }) });
		const warned = entry('h-warned', { cluster: cluster({ kinds: [kind('Node', 3), { ...kind('Pod', 9), warning: 1, total: 10 }] }) });
		expect(names(sortEntries([...all, limited, warned], 'problems'))).toEqual([
			'c-failing',
			'a-down',
			'd-signed-out',
			'h-warned',
			'g-limited',
			'e-vpn',
			'b-healthy',
			'f-prod'
		]);
	});

	it('puts production first', () => {
		expect(names(sortEntries(all, 'production'))[0]).toBe('f-prod');
	});

	it('puts the fullest first and the unknown last', () => {
		const sorted = names(sortEntries(all, 'cpu'));
		expect(sorted[0]).toBe('c-failing');
		expect(sorted.slice(-3)).toEqual(['a-down', 'd-signed-out', 'e-vpn']);
		expect(shareOf(failing.cluster, 'cpu')).toBe(0.75);
	});

	it('sorts names as people read numbers', () => {
		expect(names(sortEntries([entry('node-10'), entry('node-9')], 'name'))).toEqual(['node-9', 'node-10']);
	});
});

describe('groupEntries', () => {
	it('groups by label, those without one last', () => {
		const groups = groupEntries([entry('a'), entry('b', { label: 'Staging' }), entry('c', { label: 'Dev' })]);
		expect(groups.map((g) => g.label)).toEqual(['Dev', 'Staging', '']);
	});
});

describe('sourcesOf', () => {
	it('names the first file that has a context, as kubectl merges them', () => {
		const sources = sourcesOf([
			{ path: '/home/me/.kube/config', chosen: false, added: false, contexts: ['dev', 'prod'], shadowed: [], renamed: {}, separated: [], missing: false, problem: null },
			{ path: '/tmp/team.yaml', chosen: true, added: false, contexts: ['prod', 'team'], shadowed: ['prod'], renamed: {}, separated: [], missing: false, problem: null }
		]);
		expect(sources).toEqual({ dev: '/home/me/.kube/config', prod: '/home/me/.kube/config', team: '/tmp/team.yaml' });
	});
});

describe('fleet prefs', () => {
	beforeEach(() => {
		const items = new Map<string, string>();
		vi.stubGlobal('localStorage', {
			getItem: (key: string) => items.get(key) ?? null,
			setItem: (key: string, value: string) => void items.set(key, value),
			removeItem: (key: string) => void items.delete(key)
		});
	});

	it('starts with cards by name and keeps a choice', () => {
		expect(loadFleetPrefs()).toEqual({ layout: 'cards', sort: 'name', group: false });
		saveFleetPrefs({ layout: 'table', sort: 'cpu', group: true });
		expect(loadFleetPrefs()).toEqual({ layout: 'table', sort: 'cpu', group: true });
	});

	it('ignores values it does not know', () => {
		localStorage.setItem('kubri.clusters', '{"layout":"grid","sort":"age"}');
		expect(loadFleetPrefs()).toEqual({ layout: 'cards', sort: 'name', group: false });
	});
});
