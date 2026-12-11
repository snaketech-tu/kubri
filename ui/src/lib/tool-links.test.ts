import { describe, expect, it } from 'vitest';
import type { Integration } from './api';
import { browserTools } from './tool-links';

const service = { via: 'service', namespace: 'monitoring', name: 'x', port: 80, https: false } as const;

function tool(id: Integration['id'], more: Partial<Integration> = {}): Integration {
	return { id, name: id, endpoint: service, source: 'found', version: null, error: null, ...more };
}

describe('the tools the Overview opens', () => {
	it('are the ones found that answer, in a fixed order', () => {
		const items = [tool('argocd'), tool('loki'), tool('alertmanager'), tool('prometheus'), tool('grafana'), tool('flux', { endpoint: null })];
		expect(browserTools({ items })).toEqual(['grafana', 'prometheus', 'alertmanager', 'loki', 'argocd']);
	});

	it('leave out Argo CD when Kubri knows it only by its resources', () => {
		expect(browserTools({ items: [tool('argocd', { endpoint: null })] })).toEqual([]);
	});

	it('leave out tools that are off, missing or do not answer', () => {
		const items = [
			tool('grafana', { source: 'off' }),
			tool('prometheus', { error: 'connection refused' }),
			tool('loki', { source: 'missing', endpoint: null })
		];
		expect(browserTools({ items })).toEqual([]);
		expect(browserTools(null)).toEqual([]);
	});

	it('keep a tool that only the browser reaches', () => {
		const items = [tool('grafana', { error: 'wants a client certificate', browserOnly: 'certificate' })];
		expect(browserTools({ items })).toEqual(['grafana']);
	});

	it('show Loki only with a Grafana to open its logs in', () => {
		expect(browserTools({ items: [tool('loki')] })).toEqual([]);
		// Grafana asks Loki itself, so Loki need not answer Kubri.
		const items = [tool('grafana'), tool('loki', { error: 'connection refused' })];
		expect(browserTools({ items })).toEqual(['grafana', 'loki']);
	});
});
