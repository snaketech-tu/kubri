<script lang="ts">
	import { onMount } from 'svelte';
	import { backend, type AgentAppChange, type AgentAppInfo, type AgentLink, type ExplainClis, type ExplainProvider } from '../api';
	import { errorMessage } from '../format';
	import { t } from '../i18n';
	import { agentFor, agentOf, setupDone, withAgent } from '../setup';
	import { app } from '../state.svelte';
	import AgentAppDialog from './AgentAppDialog.svelte';
	import Select from './Select.svelte';

	/**
	 * The setup's agents step: the apps on this computer that can use Kubri, each added as a named
	 * agent with the rights chosen here, and who answers Explain.
	 */
	type Rights = { mayChange: boolean; secrets: boolean };

	let apps = $state<AgentAppInfo[] | null>(null);
	let refused = $state(false);
	let clis = $state<ExplainClis | null>(null);
	let chosen = $state<Record<string, Rights>>({});
	let pending = $state<{ info: AgentAppInfo; change: AgentAppChange; link: AgentLink | null } | null>(null);

	const agents = $derived(app.prefs.settings.agents);
	const explain = $derived(app.prefs.settings.explain);
	const found = $derived((apps ?? []).filter((a) => a.found !== null || a.setUp));
	const missing = $derived((apps ?? []).filter((a) => a.found === null && !a.setUp));
	const rightsOptions = $derived([
		{ value: 'read' as const, label: t('Only read') },
		{ value: 'change' as const, label: t('Read and change') }
	]);

	onMount(() => {
		backend.call('agentApps').then(
			(list) => {
				apps = list;
				for (const info of list) {
					const agent = agentOf(agents.named, info);
					chosen[info.app] = { mayChange: (agent?.mayChange ?? false) && !info.stdioOnly, secrets: agent?.secrets ?? false };
				}
			},
			() => (refused = true)
		);
		backend.call('explainClis').then(
			(c) => (clis = c),
			() => (clis = null)
		);
	});

	function rights(info: AgentAppInfo): Rights {
		return chosen[info.app] ?? { mayChange: false, secrets: false };
	}

	/** Whether the app's entry already matches what is chosen for it. */
	function current(info: AgentAppInfo): boolean {
		const agent = agentOf(agents.named, info);
		const want = rights(info);
		return (
			info.setUp &&
			agent !== null &&
			info.agent === agent.id &&
			agent.mayChange === want.mayChange &&
			agent.secrets === want.secrets &&
			info.connects === want.mayChange
		);
	}

	/** The address of the running Kubri for agents that may change things, turned on if needed. */
	async function endpoint(): Promise<string | null> {
		const connection = await backend.agentConnection();
		if (connection.url) return connection.url;
		app.toast(connection.error ?? t('Kubri could not offer MCP on this computer'), 'bad');
		return null;
	}

	async function add(info: AgentAppInfo) {
		const agent = agentFor(agents.named, info, rights(info));
		const http = agents.http || agent.mayChange;
		if (!(await app.prefs.setAgentSettings({ ...agents, http, named: withAgent(agents.named, agent) }))) return;
		const url = agent.mayChange ? await endpoint() : null;
		if (agent.mayChange && !url) return;
		await preview(info, { agent: agent.id, url });
	}

	async function preview(info: AgentAppInfo, link: AgentLink | null) {
		try {
			const change = await backend.call('previewAgentApp', { app: info.app, link });
			pending = { info, change, link };
		} catch (err) {
			app.toast(errorMessage(err), 'bad');
		}
	}

	function closed(done: AgentAppInfo | null) {
		if (done) apps = (apps ?? []).map((a) => (a.app === done.app ? done : a));
		pending = null;
	}

	/** Who can answer Explain: the agents found here that Kubri can run, a key, or nobody. */
	const answerers = $derived.by(() => {
		const list: { provider: ExplainProvider | 'key'; name: string; detail: string }[] = [];
		for (const cli of clis?.reason ? [] : (clis?.clis ?? [])) {
			if (cli.path) list.push({ provider: cli.provider, name: cli.provider === 'claude' ? 'Claude Code' : 'Codex', detail: t('on this computer, without a key') });
		}
		list.push({ provider: 'key', name: t('API key…'), detail: 'Anthropic, OpenAI, OpenRouter' });
		list.push({ provider: 'none', name: t('Off'), detail: t('Explain is not offered') });
		return list;
	});

	function answering(provider: ExplainProvider | 'key') {
		const now = explain.provider;
		if (provider === 'key') return now === 'anthropic' || now === 'openai' || now === 'openrouter';
		return now === provider;
	}

	function answer(provider: ExplainProvider | 'key') {
		if (provider === 'key') {
			// The key is entered in the settings, which the setup makes way for.
			setupDone();
			app.setupStep = null;
			app.showConfig('explain');
			return;
		}
		void app.prefs.setExplainSettings({ provider, model: '', baseUrl: '' });
	}

	function otherAgents() {
		setupDone();
		app.setupStep = null;
		app.showConfig('agents');
	}
</script>

<p class="lead">
	{t('Kubri is an MCP server. Connect the agents you use; each one gets rights of its own, and you confirm every change in this window.')}
</p>

{#if refused}
	<p class="note">{t('Here, agents would connect to the server Kubri runs on. The settings have the commands to paste into an agent.')}</p>
	<button class="link" onclick={otherAgents}>{t('Open AI agent settings')}</button>
{:else if apps === null}
	<p class="note">{t('Looking for agents on this computer…')}</p>
{:else}
	<h3>{t('Found on this computer')}</h3>
	{#if found.length}
		<ul class="apps">
			{#each found as info (info.app)}
				{@const want = rights(info)}
				<li>
					<span class="icon" aria-hidden="true">{info.name.slice(0, 2)}</span>
					<div class="who">
						<strong>
							{info.name}
							{#if info.setUp && agentOf(agents.named, info)}<span class="badge">{t('Set up')}</span>{/if}
						</strong>
						<code>{info.problem ?? info.found ?? info.file}</code>
					</div>
					<Select
						compact
						value={want.mayChange ? 'change' : 'read'}
						options={info.stdioOnly ? rightsOptions.slice(0, 1) : rightsOptions}
						onchange={(value) => (chosen[info.app] = { ...want, mayChange: value === 'change' })}
						aria-label={t('What {name} may do', { name: info.name })}
					/>
					<label class="inline">
						<input type="checkbox" checked={want.secrets} onchange={(e) => (chosen[info.app] = { ...want, secrets: e.currentTarget.checked })} />
						{t('Secret values')}
					</label>
					<span class="buttons">
						{#if info.problem === null && !current(info)}
							<button class:primary={!info.setUp} onclick={() => add(info)}>{info.setUp ? t('Set up again…') : t('Add…')}</button>
						{/if}
						{#if info.setUp}
							<button onclick={() => preview(info, null)}>{t('Remove…')}</button>
						{/if}
					</span>
				</li>
			{/each}
		</ul>
	{:else}
		<p class="note">{t('Kubri found no agents it knows on this computer.')}</p>
	{/if}
	<p class="note">
		{#if missing.length}{t('Not found on this computer: {apps}', { apps: missing.map((a) => a.name).join(', ') })}{/if}
		<button class="link" onclick={otherAgents}>{t('Another agent: commands to paste…')}</button>
	</p>
{/if}

<h3>{t('Who answers “Explain” in Kubri?')}</h3>
<div class="answerers" role="radiogroup" aria-label={t('Who answers “Explain” in Kubri?')}>
	{#each answerers as a (a.provider)}
		<label class:chosen={answering(a.provider)}>
			<input type="radio" name="explain" checked={answering(a.provider)} onchange={() => answer(a.provider)} />
			<span><strong>{a.name}</strong><small>{a.detail}</small></span>
		</label>
	{/each}
</div>

{#if pending}
	<AgentAppDialog {...pending} onclose={closed} />
{/if}

<style>
	.lead {
		margin: 0 0 18px;
		color: var(--text-muted);
	}
	h3 {
		margin: 18px 0 8px;
		font-size: 13.5px;
	}
	.note {
		margin: 8px 0 0;
		color: var(--text-muted);
		font-size: 12.5px;
	}
	.apps {
		margin: 0;
		padding: 0;
		list-style: none;
		border: 1px solid var(--border);
		border-radius: 10px;
	}
	.apps li {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 12px;
		padding: 10px 12px;
	}
	.apps li + li {
		border-top: 1px solid var(--border-subtle);
	}
	.icon {
		display: inline-grid;
		place-items: center;
		width: 30px;
		height: 30px;
		border-radius: 8px;
		background: var(--surface-2);
		font-size: 12px;
		font-weight: 600;
	}
	.who {
		display: flex;
		flex: 1 1 180px;
		flex-direction: column;
		min-width: 0;
	}
	.who code {
		overflow: hidden;
		color: var(--text-muted);
		font-family: var(--mono);
		font-size: 11.5px;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.badge {
		margin-left: 6px;
		padding: 1px 7px;
		border-radius: 999px;
		background: color-mix(in srgb, var(--ok) 15%, transparent);
		color: var(--ok);
		font-size: 11px;
		font-weight: 600;
	}
	.inline {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		font-size: 12.5px;
	}
	.buttons {
		display: flex;
		gap: 6px;
		margin-left: auto;
	}
	.buttons button {
		padding: 5px 12px;
		border: 1px solid var(--border);
		border-radius: 8px;
		background: var(--surface-1);
		font-size: 12.5px;
	}
	.buttons .primary {
		border-color: var(--accent);
		background: var(--accent);
		color: var(--on-accent);
	}
	.link {
		padding: 0;
		border: 0;
		background: none;
		color: var(--accent);
		font-size: 12.5px;
	}
	.answerers {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
		gap: 10px;
	}
	.answerers label {
		display: flex;
		align-items: flex-start;
		gap: 8px;
		padding: 10px 14px;
		border: 1px solid var(--border);
		border-radius: 10px;
		cursor: pointer;
	}
	.answerers label.chosen {
		border-color: var(--accent);
		box-shadow: 0 0 0 1px var(--accent);
	}
	.answerers label:focus-within {
		outline: 2px solid var(--accent);
		outline-offset: 2px;
	}
	.answerers span {
		display: flex;
		flex-direction: column;
	}
	.answerers small {
		color: var(--text-muted);
	}
</style>
