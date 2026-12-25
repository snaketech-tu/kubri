<script lang="ts">
	import { untrack } from 'svelte';
	import { t } from '../i18n';
	import { coreText } from '../i18n/errors';
	import { roving } from '../roving';
	import { isTauri } from '@tauri-apps/api/core';
	import {
		httpSnippets,
		installedClis,
		installedFirst,
		shownToken,
		stdioSnippets,
		type AgentCli,
		type AgentSnippet
	} from '../agents';
	import { backend, type AgentConnection } from '../api';
	import { errorMessage } from '../format';
	import { app } from '../state.svelte';
	import AgentCallsDialog from './AgentCallsDialog.svelte';

	let connection = $state<AgentConnection | null>(null);
	let installed = $state<Set<AgentCli> | null>(null);
	let showToken = $state(false);
	let showCalls = $state(false);
	let way = $state<'http' | 'stdio'>('http');
	const desktop = isTauri();

	const agents = $derived(app.prefs.settings.agents);
	const token = $derived(connection?.token ?? 'TOKEN');
	const snippets = $derived<AgentSnippet[]>(
		installedFirst(!connection ? [] : way === 'http' ? httpSnippets(connection, token) : stdioSnippets(connection), installed)
	);

	async function refresh() {
		try {
			connection = await backend.agentConnection();
		} catch {
			// Shown as missing; the settings page still works.
		}
	}

	/** Looks for Claude Code, Codex and Antigravity on this computer, without holding up the page. */
	async function findClis() {
		try {
			installed = installedClis(await backend.call('explainClis'));
		} catch {
			installed = null;
		}
	}

	$effect(() => {
		void untrack(refresh);
		void untrack(findClis);
	});

	async function update(change: Partial<typeof agents>) {
		await app.prefs.setAgentSettings({ ...agents, ...change });
		await refresh();
	}

	/** Whether agents may change `context`, as the core decides: never on production, read-only or locked ones. */
	function mayChange(context: string) {
		const s = app.prefs.contextSettingsOf(context);
		return s.agentWrites && !s.production && !s.readOnly && !s.locked;
	}

	/** Why agents may never change `context`, or null when its setting decides. */
	function neverChanged(context: string) {
		const s = app.prefs.contextSettingsOf(context);
		if (s.production) return t('Production');
		if (s.readOnly) return t('Read-only');
		return s.locked ? t('Locked') : null;
	}

	function allowChanges(context: string, agentWrites: boolean) {
		void app.prefs.setContextSettings(context, { ...app.prefs.contextSettingsOf(context), agentWrites });
	}

	/** Goes to the Explain section; scrolls there also when it was the section asked for last. */
	function openExplain() {
		app.showConfig('explain');
		document.getElementById('config-explain')?.scrollIntoView({ block: 'start' });
	}

	async function newToken() {
		try {
			connection = await backend.newAgentToken();
			app.toast(t('New token made: agents using the old one must be set up again'));
		} catch (err) {
			app.toast(errorMessage(err), 'bad');
		}
	}

	/** Copies `text`, and says so with `done`. */
	function copy(text: string, done: string) {
		navigator.clipboard.writeText(text).then(
			() => app.toast(done),
			(err: unknown) => app.toast(errorMessage(err), 'bad')
		);
	}

	/** What a snippet looks like on screen, with the token hidden unless shown. */
	function display(snippet: AgentSnippet) {
		return connection?.token ? snippet.text.replaceAll(connection.token, shownToken(connection.token, showToken)) : snippet.text;
	}
</script>

<div class="block">
	<h2 id="config-agents">{t('AI agents')}</h2>
	<p class="muted">
		{t('AI agents such as Claude Code, Codex or Cursor can use Kubri through MCP: they read your clusters with your permissions and change them only where you allow it. Secrets stay hidden and every call is logged.')}
	</p>
	<p class="muted small">
		{t('Kubri can also ask Claude Code, Codex or Antigravity to explain a problem. That is set up under Explain.')}
		<button class="link" onclick={openExplain}>{t('Open Explain settings')}</button>
	</p>

	<div class="ways" role="tablist" aria-label={t('How agents connect')} {@attach roving({ items: '[role="tab"]', orientation: 'horizontal', activate: true })}>
		<button role="tab" aria-selected={way === 'http'} class:active={way === 'http'} onclick={() => (way = 'http')}>
			{t('Through this Kubri (HTTP)')}
		</button>
		<button role="tab" aria-selected={way === 'stdio'} class:active={way === 'stdio'} onclick={() => (way = 'stdio')}>
			{t('The agent starts Kubri (stdio)')}
		</button>
	</div>

	{#if way === 'http'}
		<label class="check">
			<input type="checkbox" checked={agents.http} onchange={(e) => update({ http: e.currentTarget.checked })} />
			<span>
				<strong>{t('Serve MCP on this computer')}</strong>
				<small>
					{t('While Kubri runs, agents connect to it with a token. Changes are possible only on contexts that allow them, and you allow each one in this window.')}
				</small>
			</span>
		</label>
		{#if desktop && agents.http}
			<label class="port">
				<span>{t('Port')}</span>
				<input
					type="number"
					min="1024"
					max="65535"
					value={agents.port}
					onchange={(e) => {
						const port = Number(e.currentTarget.value);
						if (port >= 1024 && port <= 65535) void update({ port });
						else app.toast(t('Pick a port from 1024 to 65535'), 'bad');
					}}
				/>
			</label>
		{/if}
		{#if connection?.error}
			<p class="error">{coreText(connection.error)}</p>
		{/if}
		{#if agents.http && connection?.url}
			<div class="endpoint">
				<code>{connection.url}</code>
				{#if connection.token}
					<span class="muted">{t('token')}</span>
					<code>{shownToken(connection.token, showToken)}</code>
					<button class="small" onclick={() => (showToken = !showToken)}>{showToken ? t('Hide') : t('Show')}</button>
					<button class="small" onclick={() => connection?.token && copy(connection.token, t('Copied the token'))}>{t('Copy')}</button>
					<button class="small" onclick={newToken}>{t('New token')}</button>
				{/if}
			</div>
		{/if}
	{:else}
		<p class="muted small">
			{t('The agent runs Kubri itself and talks to it over stdin and stdout. Nothing needs to be turned on, but since no Kubri window can confirm a change this way, agents only read.')}
		</p>
	{/if}

	{#each snippets as snippet (snippet.client)}
		<div class="snippet">
			<div class="snippet-head">
				<span>
					{snippet.client}
					{#if snippet.cli && installed?.has(snippet.cli)}<span class="badge">{t('Installed')}</span>{/if}
				</span>
				<button class="small" onclick={() => copy(snippet.text, snippet.file ? t('Copied the configuration') : t('Copied the command'))}>
					{t('Copy')}
				</button>
			</div>
			<pre>{display(snippet)}</pre>
		</div>
	{/each}

	{#if way === 'http' && agents.http && app.contexts.length}
		<h3>{t('Contexts agents may change')}</h3>
		<p class="muted small">
			{t('Agents read every context. They change only those checked here, and you allow each change in this window. Production, read-only and locked contexts are never changed.')}
		</p>
		<ul class="contexts">
			{#each app.contexts as c (c.name)}
				{@const never = neverChanged(c.name)}
				<li>
					<label>
						<input
							type="checkbox"
							checked={mayChange(c.name)}
							disabled={!!never}
							onchange={(e) => allowChanges(c.name, e.currentTarget.checked)}
						/>
						<span class="name">{app.prefs.contextName(c.name)}</span>
						{#if never}<span class="muted small">{never}</span>{/if}
					</label>
				</li>
			{/each}
		</ul>
	{/if}

	<label class="check">
		<input type="checkbox" checked={agents.secrets} onchange={(e) => update({ secrets: e.currentTarget.checked })} />
		<span>
			<strong>{t('Agents may read Secret values')}</strong>
			<small>{t('Otherwise they see a Secret\'s keys and sizes, never its values.')}</small>
		</span>
	</label>

	<button class="small" onclick={() => (showCalls = true)}>{t('Show recent tool calls…')}</button>
	{#if showCalls}
		<AgentCallsDialog onclose={() => (showCalls = false)} />
	{/if}
</div>

<style>
	.block {
		margin-bottom: 14px;
		padding: 16px 18px;
		border: 1px solid var(--border);
		border-radius: 10px;
		background: var(--surface-1);
	}
	h2 {
		margin: 0 0 8px;
		font-size: 15px;
	}
	h3 {
		margin: 18px 0 8px;
		font-size: 13px;
	}
	p {
		margin: 0 0 12px;
	}
	.muted {
		color: var(--text-muted);
	}
	.small {
		font-size: 12px;
	}
	.error {
		color: var(--bad);
	}
	.ways {
		display: inline-flex;
		margin-bottom: 14px;
		border: 1px solid var(--border);
		border-radius: 8px;
		overflow: hidden;
	}
	.ways button {
		padding: 6px 12px;
		border: none;
		background: var(--surface-1);
		font-size: 13px;
	}
	.ways button + button {
		border-left: 1px solid var(--border);
	}
	.ways button.active {
		background: var(--accent);
		color: var(--on-accent);
	}
	.check {
		display: grid;
		grid-template-columns: auto 1fr;
		gap: 8px;
		align-items: start;
		margin: 0 0 12px;
		font-size: 13px;
	}
	.check input {
		margin-top: 3px;
	}
	.check span {
		display: grid;
		gap: 1px;
	}
	.check small {
		color: var(--text-muted);
		font-size: 12px;
	}
	.port {
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 0 0 12px 24px;
		font-size: 12px;
		color: var(--text-muted);
	}
	.port input {
		width: 90px;
	}
	.endpoint {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		margin: 0 0 8px 24px;
		font-size: 12.5px;
	}
	code,
	pre {
		font-family: var(--mono);
	}
	button.small {
		padding: 2px 8px;
		border: 1px solid var(--border);
		border-radius: 6px;
		background: var(--surface-1);
		font-size: 12px;
	}
	.snippet {
		margin: 0 0 12px;
		border: 1px solid var(--border);
		border-radius: 8px;
		overflow: hidden;
	}
	.snippet-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		padding: 5px 10px;
		background: var(--surface-2);
		font-size: 12px;
		color: var(--text-muted);
	}
	.badge {
		margin-left: 6px;
		padding: 1px 6px;
		border-radius: 999px;
		background: color-mix(in srgb, var(--ok) 14%, transparent);
		color: var(--ok);
		font-size: 11px;
	}
	.link {
		padding: 0;
		border: none;
		background: none;
		color: var(--accent);
		font-size: inherit;
		text-decoration: underline;
	}
	.contexts {
		max-height: 240px;
		margin: 0 0 14px;
		padding: 4px 0;
		overflow: auto;
		list-style: none;
		border: 1px solid var(--border);
		border-radius: 8px;
	}
	.contexts label {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 3px 10px;
		font-size: 13px;
	}
	.contexts .name {
		overflow-wrap: anywhere;
	}
	pre {
		margin: 0;
		padding: 8px 12px;
		overflow: auto;
		font-size: 12px;
		line-height: 1.5;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
</style>
