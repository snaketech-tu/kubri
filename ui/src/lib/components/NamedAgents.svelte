<script lang="ts">
	import { agentId, httpSnippets, shownToken, stdioSnippets } from '../agents';
	import { backend, type AgentConnection, type NamedAgent } from '../api';
	import { errorMessage } from '../format';
	import { t } from '../i18n';
	import { app } from '../state.svelte';
	import AgentApps from './AgentApps.svelte';
	import AgentSnippets from './AgentSnippets.svelte';
	import Select from './Select.svelte';

	let { connection = $bindable() }: { connection: AgentConnection | null } = $props();

	const agents = $derived(app.prefs.settings.agents);
	let open = $state<string | null>(null);
	let shown = $state(false);
	let name = $state('');

	const rights = $derived([
		{ value: 'read' as const, label: t('Only read') },
		{ value: 'change' as const, label: t('Read and change') }
	]);

	function save(named: NamedAgent[]) {
		return app.prefs.setAgentSettings({ ...agents, named });
	}

	function change(id: string, patch: Partial<NamedAgent>) {
		void save(agents.named.map((a) => (a.id === id ? { ...a, ...patch } : a)));
	}

	async function add(e: SubmitEvent) {
		e.preventDefault();
		const trimmed = name.trim();
		if (!trimmed) return;
		const id = agentId(
			trimmed,
			agents.named.map((a) => a.id)
		);
		if (await save([...agents.named, { id, name: trimmed, mayChange: false, secrets: false }])) {
			name = '';
			open = id;
			connection = await backend.agentConnection();
		}
	}

	async function remove(agent: NamedAgent) {
		if (await save(agents.named.filter((a) => a.id !== agent.id))) {
			app.toast(t('Removed {name}: it can no longer connect', { name: agent.name }));
		}
	}

	async function newToken(agent: NamedAgent) {
		try {
			connection = await backend.newAgentToken(agent.id);
			app.toast(t('New token made: set {name} up again', { name: agent.name }));
		} catch (err) {
			app.toast(errorMessage(err), 'bad');
		}
	}

	function copyToken(token: string) {
		navigator.clipboard.writeText(token).then(
			() => app.toast(t('Copied the token')),
			(err: unknown) => app.toast(errorMessage(err), 'bad')
		);
	}
</script>

<h3>{t('Your agents')}</h3>
<p class="muted small">
	{t('Add each agent you use by name. It gets a token of its own and its own rights, and you can lock it out without setting up the others again.')}
</p>

{#if agents.named.length}
	<ul class="agents">
		{#each agents.named as agent (agent.id)}
			{@const token = connection?.tokens[agent.id] ?? null}
			<li>
				<div class="row">
					<strong>{agent.name}</strong>
					<Select
						compact
						value={agent.mayChange ? 'change' : 'read'}
						options={rights}
						onchange={(value) => change(agent.id, { mayChange: value === 'change' })}
						aria-label={t('What {name} may do', { name: agent.name })}
					/>
					<label class="inline">
						<input type="checkbox" checked={agent.secrets} onchange={(e) => change(agent.id, { secrets: e.currentTarget.checked })} />
						{t('Secret values')}
					</label>
					<span class="grow"></span>
					<button class="small" aria-expanded={open === agent.id} onclick={() => (open = open === agent.id ? null : agent.id)}>
						{open === agent.id ? t('Hide setup') : t('Set up…')}
					</button>
					<button class="small" onclick={() => remove(agent)}>{t('Remove')}</button>
				</div>
				{#if open === agent.id && connection}
					<div class="setup">
						{#if !agent.mayChange}
							<p class="muted small">
								{t('{name} starts Kubri itself and only reads, even while this window is closed.', { name: agent.name })}
							</p>
							<AgentApps {agent} url={null} />
							<AgentSnippets snippets={stdioSnippets(connection, agent.id)} />
						{:else if !agents.http || !connection.url}
							<p class="muted small">
								{t('To change anything, {name} connects to this Kubri while it runs. Turn on “Serve MCP on this computer” below first.', { name: agent.name })}
							</p>
						{:else if token}
							<p class="muted small">
								{t('{name} connects to this Kubri while it runs. You allow each change in this window, and only on contexts that allow agents to change them.', { name: agent.name })}
							</p>
							<AgentApps {agent} url={connection.url} />
							<div class="token">
								<span class="muted">{t('token')}</span>
								<code>{shownToken(token, shown)}</code>
								<button class="small" onclick={() => (shown = !shown)}>{shown ? t('Hide') : t('Show')}</button>
								<button class="small" onclick={() => copyToken(token)}>{t('Copy')}</button>
								<button class="small" onclick={() => newToken(agent)}>{t('New token')}</button>
							</div>
							<AgentSnippets snippets={httpSnippets(connection, token)} {token} showToken={shown} />
						{/if}
					</div>
				{/if}
			</li>
		{/each}
	</ul>
{/if}

<form class="add" onsubmit={add}>
	<input bind:value={name} placeholder={t('Name, such as Codex')} aria-label={t('Name of the agent')} maxlength="60" />
	<button type="submit" class="small" disabled={!name.trim()}>{t('Add agent')}</button>
</form>

<style>
	h3 {
		margin: 18px 0 6px;
		font-size: 13px;
	}
	p {
		margin: 0 0 10px;
	}
	.muted {
		color: var(--text-muted);
	}
	.small {
		font-size: 12px;
	}
	.agents {
		margin: 0 0 10px;
		padding: 0;
		list-style: none;
		border: 1px solid var(--border);
		border-radius: 8px;
	}
	.agents li + li {
		border-top: 1px solid var(--border-subtle);
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 10px;
		padding: 8px 10px;
		font-size: 13px;
	}
	.row strong {
		min-width: 110px;
	}
	.inline {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		font-size: 12.5px;
	}
	.grow {
		flex: 1;
	}
	.setup {
		padding: 0 10px 4px;
	}
	.token {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		margin: 0 0 10px;
		font-size: 12.5px;
	}
	code {
		font-family: var(--mono);
	}
	button.small {
		padding: 2px 8px;
		border: 1px solid var(--border);
		border-radius: 6px;
		background: var(--surface-1);
		font-size: 12px;
	}
	.add {
		display: flex;
		gap: 8px;
		margin: 0 0 16px;
	}
	.add input {
		flex: 0 1 260px;
	}
</style>
