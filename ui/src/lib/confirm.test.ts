import { afterEach, describe, expect, it, vi } from 'vitest';
import { confirmation, fetchConfirmed } from './confirm.svelte';

const OPTIONS = { challenge: 'AQID', rpId: 'pc.example.ts.net', allowCredentials: [{ type: 'public-key' as const, id: 'BAU' }] };

function server(...replies: Response[]) {
	const fetch = vi.fn<typeof globalThis.fetch>();
	for (const reply of replies) fetch.mockResolvedValueOnce(reply);
	vi.stubGlobal('fetch', fetch);
	return fetch;
}

const json = (status: number, body: unknown) => new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });

describe('confirming a change with the passkey', () => {
	afterEach(() => {
		confirmation.cancel();
		vi.unstubAllGlobals();
	});

	it('passes answers through that ask for nothing', async () => {
		const fetch = server(json(200, { ok: true }));
		const reply = await fetchConfirmed('/api/call', { method: 'POST', body: '{}' }, 'Scale');
		expect(reply.status).toBe(200);
		expect(fetch).toHaveBeenCalledTimes(1);
		expect(confirmation.waiting).toBeNull();
	});

	it('asks the user, then sends the same body again with the signed answer', async () => {
		const fetch = server(json(428, { error: 'confirm this with your passkey', confirm: OPTIONS }), json(200, { done: true }));
		const body = JSON.stringify({ call: 'scale', args: { replicas: 2 } });
		const sent = fetchConfirmed('/api/call', { method: 'POST', headers: { 'content-type': 'application/json' }, body }, 'Scale web');
		await vi.waitFor(() => expect(confirmation.waiting).not.toBeNull());
		expect(confirmation.waiting?.what).toBe('Scale web');
		expect(confirmation.waiting?.options).toEqual(OPTIONS);
		confirmation.waiting?.resolve('c2lnbmVk');
		const reply = await sent;
		expect(await reply.json()).toEqual({ done: true });
		const [url, again] = fetch.mock.calls[1];
		expect(url).toBe('/api/call');
		expect(again?.body).toBe(body);
		expect(again?.headers).toEqual({ 'content-type': 'application/json', 'kubri-confirm': 'c2lnbmVk' });
	});

	it('sends nothing more when the user cancels', async () => {
		const fetch = server(json(428, { confirm: OPTIONS }));
		const sent = fetchConfirmed('/api/call', { method: 'POST', body: '{}' }, 'Delete');
		await vi.waitFor(() => expect(confirmation.waiting).not.toBeNull());
		confirmation.cancel();
		await expect(sent).rejects.toThrow('Not confirmed with your passkey');
		expect(fetch).toHaveBeenCalledTimes(1);
		expect(confirmation.waiting).toBeNull();
	});

	it('says what the server said when it asks without saying how', async () => {
		server(json(428, { error: 'something else' }));
		await expect(fetchConfirmed('/api/call', { method: 'POST', body: '{}' }, 'Delete')).rejects.toThrow('something else');
	});
});
