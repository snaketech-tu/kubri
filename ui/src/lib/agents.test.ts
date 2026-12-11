import { describe, expect, it } from 'vitest';
import { callArguments, httpSnippets, installedClis, installedFirst, stdioSnippets } from './agents';

const connection = {
	url: 'http://127.0.0.1:7879/mcp',
	error: null,
	token: 'abc',
	command: ['/Applications/Kubri.app/Contents/MacOS/kubri', '--mcp']
};

describe('agent snippets', () => {
	it('starts Kubri with --mcp over stdio', () => {
		const [code, codex, desktop] = stdioSnippets(connection);
		expect(code.text).toBe('claude mcp add kubri -- /Applications/Kubri.app/Contents/MacOS/kubri --mcp');
		expect(codex.text).toBe('codex mcp add kubri -- /Applications/Kubri.app/Contents/MacOS/kubri --mcp');
		expect(JSON.parse(desktop.text)).toEqual({
			mcpServers: { kubri: { command: '/Applications/Kubri.app/Contents/MacOS/kubri', args: ['--mcp'] } }
		});
	});

	it('quotes paths with spaces', () => {
		const [code, codex] = stdioSnippets({ ...connection, command: ['C:\\Program Files\\Kubri\\kubri.exe', '--mcp'] });
		expect(code.text).toBe("claude mcp add kubri -- 'C:\\Program Files\\Kubri\\kubri.exe' --mcp");
		expect(codex.text).toBe("codex mcp add kubri -- 'C:\\Program Files\\Kubri\\kubri.exe' --mcp");
	});

	it('sends the token to the HTTP endpoint', () => {
		const [code, codex, other] = httpSnippets(connection, 'abc');
		expect(code.text).toBe(
			"claude mcp add --transport http kubri http://127.0.0.1:7879/mcp --header 'Authorization: Bearer abc'"
		);
		expect(codex.text).toBe(
			[
				'# ~/.codex/config.toml',
				'[mcp_servers.kubri]',
				'url = "http://127.0.0.1:7879/mcp"',
				'http_headers = { Authorization = "Bearer abc" }'
			].join('\n')
		);
		expect(JSON.parse(other.text).mcpServers.kubri.headers.Authorization).toBe('Bearer abc');
		expect(httpSnippets({ ...connection, url: null }, 'abc')).toEqual([]);
	});

	it('writes arguments in one line', () => {
		expect(callArguments({ resource: 'pods', limit: 5, wide: true })).toBe('resource=pods limit=5 wide=true');
	});
});

describe('installed agents', () => {
	const cli = (provider: 'claude' | 'codex', path: string | null) => ({ provider, path, version: null });

	it('knows only tools with a path', () => {
		const found = installedClis({ reason: null, clis: [cli('claude', null), cli('codex', '/usr/local/bin/codex')] });
		expect(found).toEqual(new Set(['codex']));
	});

	it('cannot tell where Kubri may not look', () => {
		expect(installedClis({ reason: 'not in the browser', clis: [] })).toBeNull();
		expect(installedClis(null)).toBeNull();
	});

	it('puts installed tools first and keeps the rest in order', () => {
		const snippets = stdioSnippets(connection);
		expect(installedFirst(snippets, new Set(['codex'])).map((s) => s.cli)).toEqual(['codex', 'claude', undefined]);
		expect(installedFirst(snippets, new Set())).toEqual(snippets);
		expect(installedFirst(snippets, null)).toBe(snippets);
	});
});
