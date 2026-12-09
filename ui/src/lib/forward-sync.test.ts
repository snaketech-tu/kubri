import { describe, expect, it } from 'vitest';
import type { FavoriteForward } from './api';
import { appliedSync, missingFrom, removedByDefault, synced, type FileFavorite } from './forward-sync';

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
