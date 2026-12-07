import { describe, expect, it } from 'vitest';
import type { Request } from './generated/Request';
import { caller } from './rpc';

describe('caller', () => {
	it('sends each call by name with its arguments next to it', async () => {
		const sent: Request[] = [];
		const call = caller(async (request) => {
			sent.push(request);
			return { ok: request.call };
		});
		const target = { resource: { group: '', version: 'v1', plural: 'pods' }, namespace: 'shop', name: 'web' };
		expect(await call('contexts')).toEqual({ ok: 'contexts' });
		await call('addContexts', { text: 'kind: Config', names: ['one'] });
		await call('startPortForward', { target, remotePort: 80 });
		await call('helmRelease', { namespace: 'shop', name: 'web', revision: null });
		expect(sent).toEqual([
			{ call: 'contexts' },
			{ call: 'addContexts', text: 'kind: Config', names: ['one'] },
			{ call: 'startPortForward', target, remotePort: 80 },
			{ call: 'helmRelease', namespace: 'shop', name: 'web', revision: null }
		]);
	});
});
