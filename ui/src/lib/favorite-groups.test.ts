import { describe, expect, it } from 'vitest';
import type { FavoriteForward } from './api';
import { byStack, favoriteMatches, sharedPorts, stackNames } from './favorite-groups';

const favorite = (namespace: string, name: string, localPort: number, group?: string): FavoriteForward => ({
	target: { resource: { group: '', version: 'v1', plural: 'services' }, namespace, name },
	name: '',
	remotePort: 80,
	localPort,
	address: '',
	startOnConnect: false,
	group
});

describe('favorite groups', () => {
	it('lists stacks first, then the favorites in none by namespace', () => {
		const orders = favorite('shop', 'orders', 1, 'Checkout');
		const web = favorite('shop', 'web', 2);
		const pay = favorite('pay', 'pay', 3, 'Checkout');
		const search = favorite('search', 'search', 4, 'Search');
		const db = favorite('pay', 'db', 5);
		expect(byStack([orders, web, pay, search, db])).toEqual([
			{ key: 'stack/Checkout', stack: 'Checkout', namespace: '', favorites: [orders, pay] },
			{ key: 'stack/Search', stack: 'Search', namespace: '', favorites: [search] },
			{ key: 'namespace/shop', stack: null, namespace: 'shop', favorites: [web] },
			{ key: 'namespace/pay', stack: null, namespace: 'pay', favorites: [db] }
		]);
		expect(stackNames([orders, web, pay, search])).toEqual(['Checkout', 'Search']);
	});

	it('finds local ports two favorites share, in any stack', () => {
		expect([...sharedPorts([favorite('a', 'a', 1, 'X'), favorite('b', 'b', 1, 'Y'), favorite('c', 'c', 2)])]).toEqual([1]);
	});

	it('match a filter by every word, in any of their names, stack and ports', () => {
		const f = { ...favorite('shop', 'orders-api', 20001, 'Checkout flow'), name: 'Orders' };
		expect(favoriteMatches(f, 'orders')).toBe(true);
		expect(favoriteMatches(f, 'CHECKOUT shop')).toBe(true);
		expect(favoriteMatches(f, '20001')).toBe(true);
		expect(favoriteMatches(f, 'checkout pay')).toBe(false);
		expect(favoriteMatches(f, '   ')).toBe(true);
	});
});
