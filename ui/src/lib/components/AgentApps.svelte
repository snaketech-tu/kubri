<script lang="ts">
	import { onMount } from 'svelte';
	import { backend, type AgentAppChange, type AgentAppInfo, type AgentLink, type NamedAgent } from '../api';
	import { errorMessage } from '../format';
	import { t } from '../i18n';
	import { app } from '../state.svelte';
	import AgentAppDialog from './AgentAppDialog.svelte';
	import AgentLogo from './AgentLogo.svelte';

	/** Adds `agent` to the apps on this computer that can use Kubri, after showing what changes. */
	let { agent, url }: { agent: NamedAgent; url: string | null } = $props();

	let apps = $state<AgentAppInfo[] | null>(null);
	let pending = $state<{ info: AgentAppInfo; change: AgentAppChange; link: AgentLink | null } | null>(null);

	const found = $derived((apps ?? []).filter((a) => a.found !== null || a.setUp));
	const missing = $derived((apps ?? []).filter((a) => a.found === null && !a.setUp));

	onMount(() => {
		// Refused where agents would be set up on a server: the snippets below still work.
		backend.call('agentApps').then(
			(list) => (apps = list),
			() => (apps = [])
		);
	});

	function status(info: AgentAppInfo) {
		if (info.problem) return info.problem;
		if (!info.setUp) return t('Not set up');
		if (info.agent !== agent.id) return t('Set up for another agent');
		if (info.connects !== (url !== null)) {
			return info.connects ? t('Set up to change things: set it up again') : t('Set up to only read: set it up again');
		}
		return t('Set up as {name}', { name: agent.name });
	}

	async function preview(info: AgentAppInfo, remove: boolean) {
		try {
			const link = remove ? null : { agent: agent.id, url };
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
</script>

{#if found.length}
	<h4>{t('Apps on this computer')}</h4>
	<ul class="apps">
		{#each found as info (info.app)}
			{@const mine = info.setUp && info.agent === agent.id}
			{@const current = mine && info.connects === (url !== null)}
			<li>
				<AgentLogo app={info.app} name={info.name} size={22} />
				<strong>{info.name}</strong>
				<span class="muted" class:bad={info.problem !== null} class:good={current}>{status(info)}</span>
				<span class="grow"></span>
				{#if info.stdioOnly && url}
					<span class="muted">{t('Only for agents that only read')}</span>
				{:else if info.problem === null}
					<button class="small" onclick={() => preview(info, false)}>
						{mine ? t('Set up again…') : t('Add…')}
					</button>
				{/if}
				{#if mine}
					<button class="small" onclick={() => preview(info, true)}>{t('Remove…')}</button>
				{/if}
			</li>
		{/each}
	</ul>
{/if}
{#if missing.length && apps}
	<p class="muted small">
		{t('Not found on this computer: {apps}', { apps: missing.map((a) => a.name).join(', ') })}
	</p>
{/if}

{#if pending}
	<AgentAppDialog {...pending} onclose={closed} />
{/if}

<style>
	h4 {
		margin: 4px 0 6px;
		font-size: 12.5px;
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
	.bad {
		color: var(--bad);
	}
	.good {
		color: var(--ok);
	}
	.apps {
		margin: 0 0 10px;
		padding: 0;
		list-style: none;
	}
	.apps li {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 10px;
		padding: 4px 0;
		font-size: 12.5px;
	}
	.apps strong {
		min-width: 96px;
	}
	.grow {
		flex: 1;
	}
	button.small {
		padding: 2px 8px;
		border: 1px solid var(--border);
		border-radius: 6px;
		background: var(--surface-1);
		font-size: 12px;
	}
</style>
