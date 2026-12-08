import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { session } from './session.svelte';

const json = (body: unknown) => new Response(JSON.stringify(body), { status: 200, headers: { 'content-type': 'application/json' } });
const DEVICE = { name: 'iPhone', passkey: 'a2V5', endsAt: 0, rights: { access: 'look', contexts: { kind: 'all' } } };

describe('the session of a remote device', () => {
	let reload: ReturnType<typeof vi.fn>;
	let fetch: ReturnType<typeof vi.fn<typeof globalThis.fetch>>;

	beforeEach(async () => {
		reload = vi.fn();
		fetch = vi.fn<typeof globalThis.fetch>();
		vi.stubGlobal('fetch', fetch);
		vi.stubGlobal('location', { reload, hash: '', pathname: '/', search: '' });
		vi.stubGlobal('history', { replaceState: vi.fn() });
		fetch.mockResolvedValueOnce(json({ required: true, signedIn: true, method: 'device', exposure: 'private', device: DEVICE }));
		await session.check();
	});

	afterEach(() => vi.unstubAllGlobals());

	it('starts the page over when the user signs out, so nothing of the clusters stays', async () => {
		fetch.mockResolvedValueOnce(json({}));
		await session.signOut();
		expect(fetch).toHaveBeenLastCalledWith('/api/logout', expect.objectContaining({ method: 'POST' }));
		expect(reload).toHaveBeenCalledOnce();
	});

	it('starts the page over when the server ended the session', async () => {
		fetch.mockResolvedValueOnce(json({ required: true, signedIn: false, method: 'device', exposure: 'private', device: null }));
		session.expired();
		await vi.waitFor(() => expect(reload).toHaveBeenCalledOnce());
		expect(session.signedIn).toBe(false);
	});

	it('stays when the server only turned one request away', async () => {
		fetch.mockResolvedValueOnce(json({ required: true, signedIn: true, method: 'device', exposure: 'private', device: DEVICE }));
		session.expired();
		await vi.waitFor(() => expect(fetch).toHaveBeenCalledTimes(2));
		await Promise.resolve();
		expect(reload).not.toHaveBeenCalled();
	});
});
