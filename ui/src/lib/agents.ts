import type { AgentConnection, ExplainClis } from './api';
import { t } from './i18n';
import { shellQuote } from './kubectl';

/** An agent's command-line tool that Kubri can look for on this computer. */
export type AgentCli = 'claude' | 'codex';

export interface AgentSnippet {
	/** Where it goes, such as "Claude Code". */
	client: string;
	/** What to run or paste, with the token in place. */
	text: string;
	/** For a configuration file rather than a command. */
	file: boolean;
	/** The command-line tool it is for, when it is for one. */
	cli?: AgentCli;
}

const HIDDEN = '•'.repeat(12);

/** The token as shown on screen: hidden unless asked. */
export function shownToken(token: string, visible: boolean) {
	return visible ? token : HIDDEN;
}

/** How to connect common MCP clients to Kubri over stdio, which only reads. */
export function stdioSnippets(connection: AgentConnection): AgentSnippet[] {
	const [command, ...args] = connection.command;
	const add = (cli: AgentCli) => [cli, 'mcp', 'add', 'kubri', '--', command, ...args].map(shellQuote).join(' ');
	return [
		{ client: 'Claude Code', text: add('claude'), file: false, cli: 'claude' },
		{ client: 'Codex', text: add('codex'), file: false, cli: 'codex' },
		{
			client: t('Claude Desktop, Cursor and other clients'),
			text: JSON.stringify({ mcpServers: { kubri: { command, args } } }, null, 2),
			file: true
		}
	];
}

/** How to connect common MCP clients to Kubri's HTTP endpoint, where changes are possible. */
export function httpSnippets(connection: AgentConnection, token: string): AgentSnippet[] {
	if (!connection.url) return [];
	const auth = `Authorization: Bearer ${token}`;
	return [
		{
			client: 'Claude Code',
			text: ['claude', 'mcp', 'add', '--transport', 'http', 'kubri', connection.url, '--header', auth]
				.map(shellQuote)
				.join(' '),
			file: false,
			cli: 'claude'
		},
		{
			// Codex reads a token for its command line only from an environment variable, so the
			// configuration file is the one way that works without setting one up.
			client: 'Codex',
			text: [
				'# ~/.codex/config.toml',
				'[mcp_servers.kubri]',
				`url = ${JSON.stringify(connection.url)}`,
				`http_headers = { Authorization = ${JSON.stringify(`Bearer ${token}`)} }`
			].join('\n'),
			file: true,
			cli: 'codex'
		},
		{
			client: t('Other clients'),
			text: JSON.stringify(
				{ mcpServers: { kubri: { type: 'http', url: connection.url, headers: { Authorization: `Bearer ${token}` } } } },
				null,
				2
			),
			file: true
		}
	];
}

/** The agents' tools found on this computer, or null when Kubri cannot look, as in a browser. */
export function installedClis(found: ExplainClis | null): Set<AgentCli> | null {
	if (!found || found.reason) return null;
	const clis = new Set<AgentCli>();
	for (const cli of found.clis) {
		if (cli.path && (cli.provider === 'claude' || cli.provider === 'codex')) clis.add(cli.provider);
	}
	return clis;
}

/** The snippets for installed tools first, the others in their order. */
export function installedFirst(snippets: AgentSnippet[], installed: ReadonlySet<AgentCli> | null): AgentSnippet[] {
	if (!installed) return snippets;
	const has = (s: AgentSnippet) => Number(!!s.cli && installed.has(s.cli));
	return [...snippets].sort((a, b) => has(b) - has(a));
}

/** A tool call's arguments in one line, such as `resource=pods namespace=shop`. */
export function callArguments(args: Record<string, unknown>): string {
	return Object.entries(args ?? {})
		.map(([key, value]) => `${key}=${typeof value === 'string' ? value : JSON.stringify(value)}`)
		.join(' ');
}
