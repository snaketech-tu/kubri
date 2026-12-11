import { describe, expect, it } from 'vitest';
import { cliCommand, cliState, explainBlocker, foundClis } from './explain';

describe('explainBlocker', () => {
	it('sends only once a provider, a model and, for Anthropic, a key are there', () => {
		const none = { model: null, hasKey: false, blocked: null };
		expect(explainBlocker({ ...none, provider: 'none' })).toMatch(/off/);
		expect(explainBlocker({ ...none, provider: 'anthropic', model: 'claude-opus-5-5' })).toMatch(/API key/);
		expect(explainBlocker({ ...none, provider: 'anthropic', model: 'claude-opus-5-5', hasKey: true })).toBeNull();
		// Local models often need no key, but always a model name.
		expect(explainBlocker({ ...none, provider: 'openai' })).toMatch(/model/);
		expect(explainBlocker({ ...none, provider: 'openai', model: 'llama3.2' })).toBeNull();
		// OpenRouter has a default model, but takes nothing without a key.
		expect(explainBlocker({ ...none, provider: 'openrouter', model: 'openrouter/auto' })).toMatch(/OpenRouter API key/);
		expect(explainBlocker({ ...none, provider: 'openrouter', model: 'openrouter/auto', hasKey: true })).toBeNull();
	});

	it('sends with Claude Code and Codex without a key or model, unless the core says why not', () => {
		const none = { model: null, hasKey: false, blocked: null };
		expect(explainBlocker({ ...none, provider: 'claude' })).toBeNull();
		expect(explainBlocker({ ...none, provider: 'codex', model: 'gpt-6' })).toBeNull();
		const missing = 'Kubri finds no `codex` command. Install Codex, sign in with `codex login`, then try again.';
		expect(explainBlocker({ ...none, provider: 'codex', blocked: missing })).toBe(missing);
		expect(explainBlocker({ ...none, provider: 'antigravity' })).toBeNull();
	});
});

describe('cliState', () => {
	const clis = {
		reason: null,
		clis: [
			{ provider: 'claude' as const, path: '/usr/local/bin/claude', version: '2.1.3' },
			{ provider: 'codex' as const, path: null, version: null },
			{ provider: 'antigravity' as const, path: '/home/me/.local/bin/agy', version: '1.5.28' }
		]
	};

	it('says whether Claude Code and Codex are installed, before one is picked', () => {
		expect(cliState(clis, 'claude', false)).toEqual({ state: 'found', text: 'Installed, version 2.1.3' });
		expect(cliState(clis, 'codex', false).state).toBe('missing');
		expect(cliState(clis, 'antigravity', false)).toEqual({ state: 'found', text: 'Installed, version 1.5.28' });
		expect(cliState(null, 'claude', true).state).toBe('checking');
		expect(cliState(null, 'claude', false).state).toBe('unknown');
	});

	it('keeps them listed where they cannot run, and offers only those found', () => {
		const server = { reason: 'Explain can only run Claude Code and Codex here once …', clis: [] };
		expect(cliState(server, 'claude', false).state).toBe('unavailable');
		expect(foundClis(server)).toEqual([]);
		expect(foundClis(clis)).toEqual(['claude', 'antigravity']);
		expect(foundClis(null)).toEqual([]);
	});
});

describe('cliCommand', () => {
	it('names the command each tool runs as', () => {
		expect(cliCommand('claude')).toBe('claude');
		expect(cliCommand('codex')).toBe('codex');
		expect(cliCommand('antigravity')).toBe('agy');
	});
});
