import { describe, expect, it } from 'vitest';
import type { FavoriteForward } from './api';
import { appliedSync, missingFrom, portPlan, removedByDefault, synced, type FileFavorite, type PortRow } from './forward-sync';

const target = (name: string) => ({ resource: { group: '', version: 'v1', plural: 'services' }, namespace: 'shop', name });

const kept = (name: string, localPort: number, more: Partial<FavoriteForward> = {}): FavoriteForward => ({
	target: target(name),
	name: '',
	remotePort: 80,
	localPort,
	address: '',
	startOnConnect: false,
	...more
});

const file = (name: string, more: Partial<FileFavorite> = {}): FileFavorite => ({
	target: target(name),
	remotePort: 80,
	name: '',
	localPort: null,
	address: '',
	startOnConnect: null,
	group: '',
	env: '',
	scheme: null,
	path: null,
	...more
});

describe('a favorites file imported again', () => {
	it('changes what it says and keeps what it leaves out', () => {
		const orders = kept('orders', 20001, { group: 'Checkout', startOnConnect: true });
		expect(synced(orders, file('orders', { group: 'Checkout' })).changed).toEqual([]);
		const { favorite, changed } = synced(orders, file('orders', { name: 'Orders', localPort: 20005, group: 'Shop', env: 'ORD' }));
		expect(changed).toEqual(['name', 'localPort', 'group', 'env']);
		expect(favorite).toEqual({ ...orders, name: 'Orders', localPort: 20005, group: 'Shop', env: 'ORD' });
		// A file without a stack takes the favorite out of its stack.
		expect(synced(orders, file('orders')).changed).toEqual(['group']);
		expect(synced(orders, file('orders', { startOnConnect: false, group: 'Checkout' })).changed).toEqual(['startOnConnect']);
	});

	it('changes how a favorite opens only where the file says', () => {
		const admin = kept('admin', 20001, { scheme: 'https', path: '/admin' });
		expect(synced(admin, file('admin')).changed).toEqual([]);
		const { favorite, changed } = synced(admin, file('admin', { scheme: 'http', path: '' }));
		expect(changed).toEqual(['scheme', 'path']);
		expect(favorite).toMatchObject({ scheme: 'http', path: undefined });
	});

	it('finds the favorites it no longer has, and removes those of its stacks unless unchecked', () => {
		const cart = kept('cart', 20002, { group: 'Checkout' });
		const mine = kept('debug', 20003);
		const other = kept('search', 20004, { group: 'Search' });
		const files = [file('orders', { group: 'Checkout' })];
		const missing = missingFrom([kept('orders', 20001), cart, mine, other], files);
		expect(missing).toEqual([cart, mine, other]);
		expect(missing.map((f) => removedByDefault(f, files))).toEqual([true, false, false]);
	});

	it('applies changes in place, removes and adds at the end', () => {
		const [a, b, c] = [kept('a', 1), kept('b', 2), kept('c', 3)];
		const added = kept('d', 4);
		const changedB = { ...b, localPort: 5 };
		// Settings read again since hold equal favorites, not the same ones.
		expect(appliedSync([{ ...a }, { ...b }, { ...c }], { changed: [[b, changedB]], removed: [a], added: [added] })).toEqual([changedB, c, added]);
	});
});

describe('portPlan', () => {
	const row = (more: Partial<PortRow> = {}): PortRow => ({ problem: null, kept: false, keep: true, old: null, ...more });
	const orders = kept('orders', 20001);
	const cart = kept('cart', 20002);

	it('frees the ports of favorites a checked row changes or the import removes', () => {
		const change = row({ old: orders });
		const { planned, taken } = portPlan([change, row()], [orders, cart], [cart]);
		expect(planned).toHaveLength(2);
		expect(taken).toEqual([]);
	});

	it('leaves out unchecked rows, whose favorites keep their ports', () => {
		const change = row({ old: orders, keep: false });
		const other = row();
		const { planned, taken } = portPlan([change, other], [orders, cart], []);
		// Unchecked, the change is not made: its port stays taken, so no new row gets it.
		expect(planned).toEqual([other]);
		expect(taken).toEqual([20001, 20002]);
	});

	it('gives no port to rows that cannot be kept', () => {
		const rows = [row({ problem: 'not found' }), row({ kept: true }), row()];
		expect(portPlan(rows, [], []).planned).toEqual([rows[2]]);
	});
});
