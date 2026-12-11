import { describe, expect, it } from 'vitest';
import { dashboardTitle, formatValues, parseValues } from './dashboard-settings';

describe('dashboard settings', () => {
	it('reads and writes fixed values', () => {
		expect(parseValues(' cluster = prod-eu ,var-env=prod\nregion=eu west, broken, =x')).toEqual({
			cluster: 'prod-eu',
			env: 'prod',
			region: 'eu west'
		});
		expect(formatValues({ cluster: 'prod-eu', env: 'prod' })).toBe('cluster=prod-eu, env=prod');
		expect(formatValues(undefined)).toBe('');
		expect(parseValues(formatValues({ a: '1', b: '' }))).toEqual({ a: '1', b: '' });
	});

	it('names a pasted dashboard by its address', () => {
		expect(dashboardTitle('https://g.example/grafana/d/abc/k8s-pods?var-pod=x')).toBe('k8s pods');
		expect(dashboardTitle('https://g.example/d/abc')).toBe('abc');
		expect(dashboardTitle('not a url')).toBe('not a url');
	});
});
