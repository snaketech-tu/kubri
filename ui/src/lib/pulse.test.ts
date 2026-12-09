import { describe, expect, it } from 'vitest';
import type { Attention, AttentionObject, KindPulse, RecentEvent } from './api';
import { attentionItems, crowded, namespacePart, pushTrail, room, shortMessage, splitKinds, stateTitle, trendValue, troubled, TRAIL_LENGTH } from './pulse';

const pods = { group: '', version: 'v1', plural: 'pods' };

function event(name: string, reason: string, minutesAgo: number, count = 1): RecentEvent {
	return {
		kind: 'Warning',
		reason,
		message: `${reason} for ${name}`,
		count,
		source: 'kubelet',
		firstSeen: null,
		lastSeen: new Date(Date.UTC(2026, 9, 29, 12, 0) - minutesAgo * 60_000).toISOString(),
		objectKind: 'Pod',
		object: { resource: pods, namespace: 'shop', name }
	};
}

const deployments = { group: 'apps', version: 'v1', plural: 'deployments' };

function entry(over: Partial<Attention> = {}): Attention {
	return {
		kind: 'Pod',
		object: { resource: pods, namespace: 'shop', name: 'emails' },
		health: null,
		state: '',
		objects: [],
		unhealthy: 0,
		event: null,
		reasons: [],
		warnings: 0,
		...over
	};
}

function pod(name: string, detail: string, container: string | null = null): AttentionObject {
	return { kind: 'Pod', object: { resource: pods, namespace: 'shop', name }, health: 'failed', detail, container };
}

describe('attention items', () => {
	it('names a failing workload without any warning, by what its pods say', () => {
		const [item] = attentionItems([
			entry({
				kind: 'Deployment',
				object: { resource: deployments, namespace: 'shop', name: 'checkout' },
				health: 'failed',
				state: '0/3 ready',
				objects: [pod('checkout-1', 'CrashLoopBackOff', 'app'), pod('checkout-2', 'CrashLoopBackOff')],
				unhealthy: 3
			})
		]);
		expect(item).toMatchObject({ title: 'checkout keeps restarting', message: '0/3 ready · CrashLoopBackOff', severity: 'critical', affected: 3 });
		expect(item.target.name).toBe('checkout-1');
		expect(item.log).toEqual({ pod: pod('checkout-1', '').object, container: 'app' });
	});

	it('says what an object of no workload lacks', () => {
		const titles = attentionItems([
			entry({ kind: 'Node', object: { resource: { group: '', version: 'v1', plural: 'nodes' }, namespace: null, name: 'n1' }, health: 'failed', state: 'NotReady' }),
			entry({
				kind: 'PersistentVolumeClaim',
				object: { resource: { group: '', version: 'v1', plural: 'persistentvolumeclaims' }, namespace: 'shop', name: 'data' },
				health: 'warning',
				state: 'Pending'
			}),
			entry({ health: 'failed', objects: [pod('emails', 'OOMKilled', 'app')], unhealthy: 1 })
		]).map((i) => i.title);
		expect(titles).toEqual(['n1 is not ready', 'emails ran out of memory', 'data waits for a volume']);
	});

	it('takes the words of the warnings when the state says nothing known', () => {
		const [item] = attentionItems([entry({ event: event('emails', 'FailedScheduling', 2, 4), reasons: ['FailedScheduling'], warnings: 4 })]);
		expect(item).toMatchObject({ title: 'emails cannot be placed on a node', severity: 'warning', count: 4 });
		expect(item.target.name).toBe('emails');
	});

	it('names a missing Secret from the warnings, though the state knows it only as an error', () => {
		const warning = { ...event('emails', 'Failed', 1), message: 'Error: secret "api-token" not found' };
		const [item] = attentionItems([
			entry({ health: 'failed', objects: [pod('emails', 'CreateContainerConfigError')], unhealthy: 1, event: warning, reasons: ['Failed'] })
		]);
		expect(item.title).toBe('emails needs the Secret api-token, which does not exist');
	});

	it('puts what is wrong now before warnings about objects that are fine again', () => {
		const items = attentionItems([
			entry({ event: event('emails', 'BackOff', 5), reasons: ['BackOff'] }),
			entry({ object: { resource: pods, namespace: 'shop', name: 'inventory' }, health: 'warning', state: 'Pending' }),
			entry({ object: { resource: pods, namespace: 'shop', name: 'checkout' }, health: 'failed', objects: [pod('checkout', 'CrashLoopBackOff')], unhealthy: 1 })
		]);
		expect(items.map((i) => [i.name, i.severity])).toEqual([
			['checkout', 'critical'],
			['inventory', 'warning'],
			['emails', 'warning']
		]);
	});

	it('keeps objects of the same name in different namespaces apart', () => {
		const keys = attentionItems([entry(), entry({ object: { resource: pods, namespace: 'mail', name: 'emails' } })]).map((i) => i.key);
		expect(new Set(keys).size).toBe(2);
	});
});

describe('stateTitle', () => {
	it('leaves out what it does not know', () => {
		expect(stateTitle('Pod', 'x', ['Init:ImagePullBackOff'])).toBe('x cannot pull its image');
		expect(stateTitle('Deployment', 'web', ['1/3 ready'])).toBe('web has pods that are not ready');
		expect(stateTitle('Pod', 'x', ['SomethingNew'])).toBeNull();
	});
});

describe('troubled and crowded', () => {
	it('opens a kind on its problems only when it has some', () => {
		const kind = (warning: number, failed: number, error: string | null = null): KindPulse => ({
			kind: 'Pod',
			resource: pods,
			total: 3,
			ok: 3 - warning - failed,
			warning,
			failed,
			error
		});
		expect(troubled(kind(0, 1))).toBe(true);
		expect(troubled(kind(1, 0))).toBe(true);
		expect(troubled(kind(0, 0))).toBe(false);
		expect(troubled(kind(0, 0, 'forbidden'))).toBe(false);
		expect(troubled(null)).toBe(false);
	});

	it('shows the top consumers once a resource is three quarters reserved', () => {
		const u = (requested: number) => ({ used: null, requested, waiting: 0, capacity: 100, namespace: null, partial: false });
		expect(crowded(u(80))).toBe(true);
		expect(crowded(u(50))).toBe(false);
	});
});

describe('shortMessage', () => {
	it('says a crash loop plainly, without taking the warning count for restarts', () => {
		expect(shortMessage('BackOff', 'Back-off restarting failed container checkout in pod checkout-7d_shop(0f3a-uuid)')).toBe(
			'Container checkout keeps restarting'
		);
	});
	it('names the image that cannot be pulled', () => {
		expect(shortMessage('Failed', 'Failed to pull image "ghcr.io/x/y:1": rpc error: not found')).toBe(
			'Cannot pull image ghcr.io/x/y:1'
		);
	});
	it('keeps the node count of a scheduling failure', () => {
		expect(shortMessage('FailedScheduling', '0/3 nodes are available: 3 Insufficient cpu.')).toBe(
			'Cannot be scheduled: 0/3 nodes are available'
		);
	});
	it('cuts unknown texts at the first sentence', () => {
		expect(shortMessage('Other', 'Something odd happened. More detail follows here.')).toBe('Something odd happened');
		expect(shortMessage('Other', 'x'.repeat(300)).length).toBe(138);
		expect(shortMessage('Failed', 'Error: ErrImagePull')).toBe('Error: ErrImagePull');
	});
});

describe('splitKinds', () => {
	const kind = (name: string, ok: number, warning = 0, failed = 0, error: string | null = null): KindPulse => ({
		kind: name,
		resource: pods,
		total: ok + warning + failed,
		ok,
		warning,
		failed,
		error
	});
	it('puts kinds with problems first and folds the rest', () => {
		const { problems, healthy } = splitKinds([kind('A', 3), kind('B', 1, 0, 1), kind('C', 2), kind('D', 0, 0, 0, 'forbidden')]);
		expect(problems.map((k) => k.kind)).toEqual(['B', 'D']);
		expect(healthy.map((k) => k.kind)).toEqual(['A', 'C']);
	});
	it('leaves out what the cards above already count', () => {
		const { problems } = splitKinds([kind('Pod', 1, 0, 2), kind('ReplicaSet', 0, 0, 1), kind('Node', 0, 1), kind('Deployment', 0, 0, 1)]);
		expect(problems.map((k) => k.kind)).toEqual(['Deployment']);
	});
});

describe('pushTrail', () => {
	it('keeps the latest readings', () => {
		let trail: number[] | undefined;
		for (let i = 0; i < 30; i++) trail = pushTrail(trail, i);
		expect(trail).toHaveLength(TRAIL_LENGTH);
		expect(trail?.[trail.length - 1]).toBe(29);
	});
});

describe('room', () => {
	it('counts only placed pods as reserved and flags pods that cannot fit', () => {
		const r = room({ used: 300, requested: 65_010, waiting: 64_000, capacity: 4000, namespace: null, partial: false })!;
		expect(r.reserved).toBe(1010);
		expect(r.value).toBeCloseTo(0.2525);
		expect(r.short).toBe(true);
	});

	it('does not flag waiting pods that fit into what is left', () => {
		expect(room({ used: null, requested: 1100, waiting: 100, capacity: 4000, namespace: null, partial: false })!.short).toBe(false);
	});

	it('falls back to use without requests, and to nothing without capacity', () => {
		expect(room({ used: 2000, requested: null, waiting: null, capacity: 4000, namespace: null, partial: false })).toMatchObject({ reserved: null, value: 0.5 });
		expect(room({ used: 2000, requested: 1000, waiting: null, capacity: null, namespace: null, partial: false })).toBeNull();
		expect(room({ used: null, requested: null, waiting: null, capacity: 4000, namespace: null, partial: false })).toBeNull();
	});

	it('shows the whole cluster with the selected namespace as a part of it', () => {
		const u = { used: 840, requested: 19_200, waiting: 16_000, capacity: 4000, namespace: { reserved: 600, used: 2 }, partial: false };
		expect(room(u)).toMatchObject({ reserved: 3200, free: 800, value: 0.8, short: true, namespace: { reserved: 600, used: 2 } });
		expect(namespacePart(u)).toMatchObject({ used: 2, requested: 600, waiting: null });
		expect(trendValue(u)).toBe(2);
		expect(trendValue({ ...u, namespace: { reserved: 600, used: null } })).toBe(600);
		expect(trendValue({ ...u, namespace: null })).toBe(840);
	});

	it('claims no free room when only the namespace could be counted', () => {
		const r = room({ used: null, requested: 600, waiting: 0, capacity: 4000, namespace: { reserved: 600, used: null }, partial: true })!;
		expect(r).toMatchObject({ reserved: 600, free: null, namespace: null, partial: true, short: false });
	});
});
