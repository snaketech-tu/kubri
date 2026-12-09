import { describe, expect, it } from 'vitest';
import type { FavoriteForward } from '../api';
import { byNamespace, editProblem, fewFailures, mergeEdit, same, favoriteKey, favoriteLabel, favoriteRoute } from './favorites.svelte';

const favorite = (name = '', localPort = 8080): FavoriteForward => ({
	target: { resource: { group: '', version: 'v1', plural: 'services' }, namespace: 'shop', name: 'web' },
	name,
	remotePort: 80,
	localPort,
	address: '',
	startOnConnect: false
});

describe('favorite port-forwards', () => {
	it('say what failed for the first few, and count the rest', () => {
		expect(fewFailures(['a', 'b'])).toEqual(['a', 'b']);
		expect(fewFailures(['a', 'b', 'c', 'd', 'e'])).toEqual(['a', 'b', 'c', '2 more did not work']);
	});
	it('show their name, or what they forward without one', () => {
		expect(favoriteLabel(favorite())).toBe('services/web:80 on port 8080');
		expect(favoriteLabel(favorite('  '))).toBe('services/web:80 on port 8080');
		expect(favoriteLabel(favorite('Shop'))).toBe('Shop');
		expect(favoriteRoute(favorite('Shop'))).toBe('services/web:80 on port 8080');
	});
	it('stay apart by what they forward, whatever they are named', () => {
		expect(favoriteKey(favorite('Shop'))).toBe(favoriteKey(favorite('Other')));
		expect(favoriteKey(favorite('Shop', 8080))).not.toBe(favoriteKey(favorite('Shop', 8081)));
	});
	it('group by namespace in the order they were kept', () => {
		const at = (namespace: string, name: string): FavoriteForward => ({ ...favorite(), target: { ...favorite().target, namespace, name } });
		const [a, b, c] = [at('shop', 'a'), at('pay', 'b'), at('shop', 'c')];
		expect(byNamespace([a, b, c])).toEqual([
			{ namespace: 'shop', favorites: [a, c] },
			{ namespace: 'pay', favorites: [b] }
		]);
	});
	it('can be changed unless another favorite forwards the same or takes the local port', () => {
		const web = favorite('Web', 8080);
		const api: FavoriteForward = { ...favorite('', 9090), target: { ...favorite().target, name: 'api' } };
		const kept = [web, api];
		expect(editProblem(kept, web, { ...web, name: 'Shop' })).toBeNull();
		expect(editProblem(kept, web, { ...web, localPort: 8081 })).toBeNull();
		expect(editProblem(kept, web, { ...web, remotePort: 8443 })).toBeNull();
		expect(editProblem(kept, web, { ...api, name: 'Web' })).toBe('same');
		expect(editProblem(kept, web, { ...web, localPort: 9090 })).toBe('port');
		// Settings read again hold an equal favorite, not the same object.
		expect(editProblem(kept, { ...web }, { ...web, remotePort: 81 })).toBeNull();
	});
	it('keep what changed meanwhile unless the edit changed it too', () => {
		const old = favorite('', 8080);
		const renamed = { ...old, name: 'Shop', startOnConnect: true };
		// The dialog changed the port only: the rename and Start on connect stay.
		expect(mergeEdit(old, renamed, { ...old, localPort: 9090 })).toEqual({ ...renamed, localPort: 9090 });
		// The dialog changed the name as well: its name wins.
		expect(mergeEdit(old, renamed, { ...old, name: 'Web' })).toEqual({ ...renamed, name: 'Web' });
		expect(mergeEdit(old, old, { ...old })).toEqual(old);
		// The dialog builds the target anew, with its fields in another order: not a change.
		const { resource, namespace, name } = old.target;
		const rebuilt = { ...old, target: { name, namespace, resource: { plural: resource.plural, version: resource.version, group: resource.group } } };
		expect(same(mergeEdit(old, renamed, rebuilt), renamed)).toBe(true);
	});
	it('take a scheme and path, and lose them again when the dialog clears them', () => {
		const old = favorite('', 8080);
		const opened = mergeEdit(old, old, { ...old, scheme: 'https', path: '/admin' });
		expect(opened).toEqual({ ...old, scheme: 'https', path: '/admin' });
		// The dialog sends an empty scheme and path as left out.
		const cleared = mergeEdit(opened, opened, { ...opened, scheme: undefined, path: undefined });
		expect(same(cleared, old)).toBe(true);
		expect(same(mergeEdit(old, old, { ...old, scheme: undefined, path: undefined }), old)).toBe(true);
	});
});
