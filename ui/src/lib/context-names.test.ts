import { describe, expect, it } from 'vitest';
import type { KubeconfigFile } from './api';
import { clashGroups, fileStem, nameProblems, serverHost, suggestNames } from './context-names';

describe('suggestNames', () => {
	it('keeps a name that is free and says something', () => {
		expect(suggestNames([{ name: 'prod', taken: false }], 'acme.yaml', ['lab'])).toEqual({ prod: 'prod' });
	});

	it('names a default context after its file', () => {
		const offered = [{ name: 'default', server: 'https://10.0.0.1:6443', taken: false }];
		expect(suggestNames(offered, 'acme-office.yaml', [])).toEqual({ default: 'acme-office' });
		// The same file name again gets a number.
		expect(suggestNames(offered, 'acme-office.yaml', ['acme-office'])).toEqual({ default: 'acme-office-2' });
	});

	it('falls back to the server, then to the name with a number', () => {
		const taken = [{ name: 'default', server: 'https://nas.local:6443', taken: true }];
		expect(suggestNames(taken, '', [])).toEqual({ default: 'nas.local' });
		expect(suggestNames(taken, 'config', [])).toEqual({ default: 'nas.local' });
		expect(suggestNames([{ name: 'default', server: null, taken: true }], '', [])).toEqual({ default: 'default-2' });
	});

	it('gives several contexts of one file different names', () => {
		const offered = [
			{ name: 'default', taken: true },
			{ name: 'lab', taken: true }
		];
		expect(suggestNames(offered, 'acme.yml', [])).toEqual({ default: 'acme-default', lab: 'acme-lab' });
	});
});

describe('nameProblems', () => {
	const existing = new Set(['office']);

	it('refuses empty, taken and repeated names', () => {
		const problems = nameProblems(['a', 'b', 'c', 'd'], { a: ' ', b: 'office', c: 'same', d: 'same ' }, existing);
		expect(Object.keys(problems)).toEqual(['a', 'b', 'c', 'd']);
	});

	it('leaves out names that can be used', () => {
		expect(nameProblems(['default'], { default: 'lab' }, existing)).toEqual({});
		// A context not chosen does not count.
		expect(nameProblems(['a'], { a: 'same', b: 'same' }, existing)).toEqual({});
	});
});

describe('fileStem and serverHost', () => {
	it('read what says something about the cluster', () => {
		expect(fileStem('acme.kubeconfig')).toBe('acme');
		expect(fileStem('kubeconfig.yaml')).toBe('');
		expect(fileStem('kubeconfig (1).yaml')).toBe('');
		expect(fileStem('acme (2).yml')).toBe('acme');
		expect(serverHost('https://api.acme.example:6443')).toBe('api.acme.example');
		expect(serverHost('https://[fd00::1]:6443')).toBe('fd00::1');
		expect(serverHost('not a url')).toBe('');
	});
});

describe('clashGroups', () => {
	const file = (path: string, contexts: string[], renamed: Record<string, string> = {}, shadowed: string[] = []): KubeconfigFile => ({
		path,
		chosen: false,
		added: false,
		contexts,
		shadowed,
		renamed,
		separated: [],
		missing: false,
		problem: null
	});

	it('puts every context of a shared name together, the one that kept it first, so each can get a display name', () => {
		const groups = clashGroups([
			file('/k/acme-office.yaml', ['default', 'tools']),
			file('/k/acme-lab.yaml', ['acme-lab'], { default: 'acme-lab' }),
			// The same as the office's default: listed once, so not a clash.
			file('/k/office-copy.yaml', ['default'], {}, ['default']),
			file('/k/acme-test.yaml', ['acme-test', 'tools-2'], { default: 'acme-test', tools: 'tools-2' })
		]);
		expect(groups).toEqual([
			{
				name: 'default',
				contexts: [
					{ name: 'default', path: '/k/acme-office.yaml' },
					{ name: 'acme-lab', path: '/k/acme-lab.yaml' },
					{ name: 'acme-test', path: '/k/acme-test.yaml' }
				]
			},
			{
				name: 'tools',
				contexts: [
					{ name: 'tools', path: '/k/acme-office.yaml' },
					{ name: 'tools-2', path: '/k/acme-test.yaml' }
				]
			}
		]);
	});

	it('has nothing when no name is shared', () => {
		expect(clashGroups([file('/k/config', ['dev', 'prod']), file('/k/lab.yaml', ['lab'])])).toEqual([]);
	});
});
