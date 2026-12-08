import type { AgentApp } from './api';
import antigravity from './assets/agents/antigravity.svg';
import cursor from './assets/agents/cursor.svg';
import geminiCli from './assets/agents/gemini-cli.svg';

/**
 * The logo of an agent app, where its maker publishes it for others to use: an image, and whether
 * it is drawn in one color, which then follows the text color. The others show their initials.
 */
export interface AgentLogo {
	src: string;
	mono: boolean;
}

export function agentLogo(app: AgentApp): AgentLogo | null {
	switch (app) {
		case 'cursor':
			return { src: cursor, mono: true };
		case 'geminiCli':
			return { src: geminiCli, mono: false };
		case 'antigravity':
			return { src: antigravity, mono: false };
		case 'claudeCode':
		case 'codex':
		case 'claudeDesktop':
		case 'vsCode':
			return null;
	}
}

/** The initials shown in place of a logo: "Cl" for Claude Code, "VS" for VS Code. */
export function initials(name: string): string {
	const words = name.split(/\s+/).filter(Boolean);
	if (words.length > 1 && /^[A-Z]{2,}$/.test(words[0])) return words[0].slice(0, 2);
	return name.slice(0, 2);
}
