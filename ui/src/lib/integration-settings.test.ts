import { describe, expect, it } from 'vitest';
import type { Integration } from './api';
import { labelPreview, modeOf, takesToken, toolStatus, valueFor } from './integration-settings';

describe('integration settings', () => {
	it('reads and writes the mode without typing off', () => {
		expect(modeOf('')).toBe('auto');
		expect(modeOf('OFF')).toBe('off');
		expect(modeOf('https://grafana.example.com')).toBe('url');
		expect(valueFor('off', 'https://grafana.example.com')).toBe('off');
		expect(valueFor('auto', 'https://grafana.example.com')).toBe('');
		expect(valueFor('url', ' https://grafana.example.com ')).toBe('https://grafana.example.com');
	});

	it('asks for a token only where Kubri sends one', () => {
		expect(takesToken('https://grafana.example.com')).toBe(true);
		expect(takesToken('http://grafana.monitoring.svc:3000')).toBe(false);
		expect(takesToken('http://grafana.monitoring.svc.cluster.local')).toBe(false);
		expect(takesToken('not a url')).toBe(false);
	});

	it('does not call a Grafana down that only the browser reaches', () => {
		const item: Integration = {
			id: 'grafana',
			name: 'Grafana',
			endpoint: null,
			source: 'settings',
			version: null,
			error: 'https://grafana.example.com asks for a client certificate, which Kubri does not send; your browser can still open it',
			browserOnly: 'certificate'
		};
		expect(toolStatus(item)).toEqual({ text: 'Your browser only', tone: 'warn' });
		expect(toolStatus({ ...item, browserOnly: undefined }).tone).toBe('bad');
		expect(toolStatus({ ...item, browserOnly: undefined, error: null, version: '11.3.0' })).toEqual({ text: 'From settings · 11.3.0', tone: 'ok' });
	});

	it('shows the label names of a template in a query and a dashboard link', () => {
		expect(labelPreview(undefined)).toEqual({ logs: '{namespace="shop", pod="web-1"}', dashboard: 'var-namespace=shop&var-pod=web-1' });
		const preview = labelPreview({ name: 'Team', namespace: 'exposed_namespace', pod: '', container: '' });
		expect(preview.logs).toBe('{exposed_namespace="shop", pod="web-1"}');
		expect(preview.dashboard).toBe('var-exposed_namespace=shop&var-pod=web-1');
	});
});
