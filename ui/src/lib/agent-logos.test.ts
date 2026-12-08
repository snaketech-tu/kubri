import { describe, expect, it } from 'vitest';
import { agentLogo, initials } from './agent-logos';

describe('agent logos', () => {
	it('shows logos only where their makers publish them, initials elsewhere', () => {
		expect(agentLogo('cursor')?.mono).toBe(true);
		expect(agentLogo('antigravity')).not.toBeNull();
		expect(agentLogo('codex')).toBeNull();
		expect(initials('Claude Code')).toBe('Cl');
		expect(initials('VS Code')).toBe('VS');
	});
});
