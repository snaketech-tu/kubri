import { beforeEach, describe, expect, it, vi } from 'vitest';
import { forgetCache, memoryKey, parseMemory, recallForward, rememberForward, withRemembered, withRememberedLocal } from './forward-memory';

const web = { resource: { group: '', version: 'v1', plural: 'services' }, namespace: 'shop', name: 'web' };
const db = { resource: { group: 'apps', version: 'v1', plural: 'statefulsets' }, namespace: 'shop', name: 'db' };

let items: Map<string, string>;

beforeEach(() => {
	items = new Map<string, string>();
	vi.stubGlobal('localStorage', {
		getItem: (key: string) => items.get(key) ?? null,
		setItem: (key: string, value: string) => void items.set(key, value),
		removeItem: (key: string) => void items.delete(key)
	});
	forgetCache();
});

describe('remembered local ports', () => {
	it('are kept per context, target and remote port', () => {
		rememberForward('dev', web, { remote: 80, local: 8081 }, 'http');
		expect(recallForward('dev', web, 80)).toEqual({ localPort: 8081, scheme: 'http' });
		expect(recallForward('prod', web, 80)).toBeUndefined();
		expect(recallForward('dev', web, 443)).toBeUndefined();
		expect(recallForward('dev', db, 80)).toBeUndefined();
		expect(recallForward(undefined, web, 80)).toBeUndefined();
	});

	it('last across reloads, in the browser storage', () => {
		rememberForward('dev', db, { remote: 5432, local: 15432 }, 'postgres');
		forgetCache();
		expect(recallForward('dev', db, 5432)).toEqual({ localPort: 15432, scheme: 'postgres' });
	});

	it('keep the scheme known before when a later start does not know it', () => {
		rememberForward('dev', web, { remote: 80, local: 8081 }, '');
		rememberForward('dev', web, { remote: 80, local: 8082 });
		expect(recallForward('dev', web, 80)).toEqual({ localPort: 8082, scheme: '' });
	});

	it('are not kept without a local port or a scheme', () => {
		rememberForward('dev', web, { remote: 80, local: 0 });
		rememberForward('dev', web, { remote: 80, local: null });
		expect(recallForward('dev', web, 80)).toBeUndefined();
	});

	it('keep the local port used before when a forward runs on any free port', () => {
		rememberForward('dev', web, { remote: 80, local: 8081 }, 'http');
		rememberForward('dev', web, { remote: 80, local: null }, '');
		expect(recallForward('dev', web, 80)).toEqual({ localPort: 8081, scheme: '' });
		rememberForward('dev', db, { remote: 9000, local: null }, '');
		expect(recallForward('dev', db, 9000)).toEqual({ scheme: '' });
	});

	it('are read again after another tab remembers one', async () => {
		// The module listens to the window it finds when it loads.
		const win = new EventTarget();
		vi.stubGlobal('window', win);
		vi.resetModules();
		const fresh = await import('./forward-memory');
		fresh.rememberForward('dev', web, { remote: 80, local: 8081 });
		items.set('kubri.forwardPorts', JSON.stringify({ [memoryKey('dev', web, 80)]: { localPort: 9091 } }));
		win.dispatchEvent(Object.assign(new Event('storage'), { key: 'kubri.forwardPorts' }));
		expect(fresh.recallForward('dev', web, 80)).toEqual({ localPort: 9091 });
		vi.unstubAllGlobals();
	});

	it('forget the oldest past the limit', () => {
		let memory = {};
		for (let i = 0; i < 5; i++) memory = withRemembered(memory, `k${i}`, { localPort: 1000 + i }, 3);
		memory = withRemembered(memory, 'k2', { localPort: 2002 }, 3);
		expect(Object.keys(memory)).toEqual(['k3', 'k4', 'k2']);
	});

	it('leave out what is not stored right', () => {
		expect(parseMemory(null)).toEqual({});
		expect(parseMemory('{nope')).toEqual({});
		expect(parseMemory('[1]')).toEqual({});
		expect(parseMemory('{"a":{"localPort":8080},"b":{"localPort":"x"},"c":null,"d":{"localPort":1,"scheme":2}}')).toEqual({
			a: { localPort: 8080 }
		});
		expect(parseMemory('{"a":{"localPort":0},"b":{"localPort":65536},"c":{"localPort":-1},"d":{"scheme":"http"}}')).toEqual({
			d: { scheme: 'http' }
		});
	});

	it('tell targets apart by kind, namespace and name', () => {
		expect(memoryKey('dev', web, 80)).not.toBe(memoryKey('dev', { ...web, namespace: null }, 80));
		expect(memoryKey('dev', web, 80)).not.toBe(memoryKey('dev', { ...web, resource: { ...web.resource, plural: 'pods' } }, 80));
	});
});

describe('the ports a forward dialog starts with', () => {
	it('take the local port used last time for that port', () => {
		rememberForward('dev', web, { remote: 80, local: 8081 });
		expect(withRememberedLocal('dev', web, { remote: 80, local: null })).toEqual({ remote: 80, local: 8081 });
		expect(withRememberedLocal('dev', web, { remote: 443, local: null })).toEqual({ remote: 443, local: null });
		expect(withRememberedLocal('dev', web, null)).toBeNull();
	});
});
