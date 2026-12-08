import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { NamedAgent } from './api';
import { agentFor, agentOf, keepStep, productionByName, setupDone, startingStep, withAgent } from './setup';

const codex: NamedAgent = { id: 'codex', name: 'Codex', mayChange: false, secrets: false };

describe('setup', () => {
	beforeEach(() => {
		const items = new Map<string, string>();
		vi.stubGlobal('localStorage', {
			getItem: (key: string) => items.get(key) ?? null,
			setItem: (key: string, value: string) => void items.set(key, value),
			removeItem: (key: string) => void items.delete(key)
		});
	});

	it('opens the first time only, and goes on where a change of language left it', () => {
		expect(startingStep()).toBe(0);
		keepStep(1);
		expect(startingStep()).toBe(1);
		keepStep(99);
		expect(startingStep()).toBe(5);
		setupDone();
		expect(startingStep()).toBeNull();
	});

	it('does not open for someone who took the tour of an earlier version', () => {
		localStorage.setItem('kubri.tour', 'seen');
		expect(startingStep()).toBeNull();
	});

	it('finds the agent of an app by its entry, then by its name', () => {
		const other: NamedAgent = { ...codex, id: 'work', name: 'Work' };
		expect(agentOf([codex, other], { name: 'Codex', agent: 'work' })).toBe(other);
		expect(agentOf([codex, other], { name: 'codex', agent: null })).toBe(codex);
		expect(agentOf([other], { name: 'Codex', agent: null })).toBeNull();
	});

	it('makes an agent for an app, or gives the known one new rights', () => {
		const rights = { mayChange: true, secrets: false };
		expect(agentFor([codex], { name: 'Codex', agent: null }, rights)).toEqual({ ...codex, mayChange: true });
		expect(agentFor([codex], { name: 'Claude Code', agent: null }, rights)).toEqual({
			id: 'claude-code',
			name: 'Claude Code',
			...rights
		});
		const changed = withAgent([codex], { ...codex, secrets: true });
		expect(changed).toEqual([{ ...codex, secrets: true }]);
		expect(withAgent([codex], { ...codex, id: 'b' })).toHaveLength(2);
	});

	it('suggests production by name, without guessing from parts of words', () => {
		expect(productionByName(['prod-eu', 'k3s-production', 'PRD', 'staging', 'product-demo', 'kind-dev', 'eu.prod.example'])).toEqual([
			'prod-eu',
			'k3s-production',
			'PRD',
			'eu.prod.example'
		]);
	});
});
