<script lang="ts">
	import { onMount } from 'svelte';
	import type { Integration, IntegrationSettings } from '../api';
	import { t } from '../i18n';
	import { app } from '../state.svelte';
	import Phrase from './Phrase.svelte';

	/**
	 * The setup's step for the connected cluster's Prometheus, Grafana and Loki: what Kubri found,
	 * and an address for one it did not.
	 */
	type Kept = 'prometheus' | 'grafana' | 'loki';
	const SHOWN: Kept[] = ['prometheus', 'grafana', 'loki'];

	let checking = $state(false);
	const context = $derived(app.cluster?.context ?? null);
	const items = $derived(
		SHOWN.map((id) => app.integrations.found?.items.find((i) => i.id === id)).filter((i): i is Integration & { id: Kept } => !!i)
	);
	let draft = $state<Record<Kept, string>>({ prometheus: '', grafana: '', loki: '' });

	onMount(() => {
		const kept: IntegrationSettings = app.contextSettings.integrations;
		draft = { prometheus: kept.prometheus, grafana: kept.grafana, loki: kept.loki };
		if (app.cluster) void check();
	});

	async function check() {
		checking = true;
		await app.integrations.load(true);
		checking = false;
	}

	function status(item: Integration): { text: string; tone: 'ok' | 'bad' | 'muted' } {
		if (item.source === 'off') return { text: t('Off'), tone: 'muted' };
		if (item.source === 'missing') return { text: t('Not found'), tone: 'muted' };
		if (item.error) return { text: t('Not answering'), tone: 'bad' };
		const how = item.source === 'settings' ? t('From settings') : t('Found');
		return { text: item.version ? `${how} · ${item.version}` : how, tone: 'ok' };
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!context) return;
		const integrations = { ...app.contextSettings.integrations, ...draft };
		if (await app.prefs.setContextSettings(context, { ...app.contextSettings, integrations })) {
			app.toast(t('Saved; looking again'));
			await check();
		}
	}
</script>

<p class="lead">
	{t('With Prometheus, Kubri shows CPU and memory over time; with Grafana and Loki, it opens dashboards and logs from any object.')}
</p>

{#if !context}
	<p class="hint">{t('Kubri is not connected to a cluster yet, so there is nothing to look for. Skip this step; Integrations finds them later.')}</p>
{:else}
	<h3><Phrase text={t('In {context}')} strong={{ context: app.prefs.contextName(context) }} /></h3>
	<form onsubmit={save}>
		<ul class="tools">
			{#each items as item (item.id)}
				{@const shown = status(item)}
				<li>
					<strong>{item.name}</strong>
					<span class="state {shown.tone}">{checking && !app.integrations.found ? t('Checking…') : shown.text}</span>
					<input
						bind:value={draft[item.id]}
						placeholder={item.source === 'found' ? t('Found by itself') : 'https://…'}
						aria-label={t('Address of {name}', { name: item.name })}
					/>
				</li>
			{/each}
		</ul>
		<div class="buttons">
			<button type="button" class="link" onclick={check} disabled={checking}>{checking ? t('Checking…') : t('Check again')}</button>
			<button type="submit">{t('Save addresses')}</button>
		</div>
	</form>
	<p class="note">{t('An address is only needed for a tool Kubri did not find, such as one outside the cluster.')}</p>
{/if}

<style>
	.lead {
		margin: 0 0 18px;
		color: var(--text-muted);
	}
	h3 {
		margin: 18px 0 8px;
		font-size: 13.5px;
		font-weight: 500;
	}
	.tools {
		margin: 0;
		padding: 0;
		list-style: none;
		border: 1px solid var(--border);
		border-radius: 10px;
	}
	.tools li {
		display: grid;
		grid-template-columns: 120px 180px 1fr;
		align-items: center;
		gap: 12px;
		padding: 10px 12px;
	}
	.tools li + li {
		border-top: 1px solid var(--border-subtle);
	}
	.state {
		font-size: 12.5px;
	}
	.state.ok {
		color: var(--ok);
	}
	.state.bad {
		color: var(--warn, var(--bad));
	}
	.state.muted {
		color: var(--text-muted);
	}
	input {
		min-width: 0;
	}
	.buttons {
		display: flex;
		justify-content: flex-end;
		align-items: center;
		gap: 12px;
		margin-top: 10px;
	}
	.buttons button[type='submit'] {
		padding: 6px 12px;
		border: 1px solid var(--border);
		border-radius: 8px;
		background: var(--surface-1);
	}
	.link {
		padding: 0;
		border: 0;
		background: none;
		color: var(--accent);
		font-size: 12.5px;
	}
	.hint {
		padding: 10px 12px;
		border-radius: 8px;
		background: var(--surface-2);
		color: var(--text-muted);
		font-size: 12.5px;
	}
	.note {
		margin: 10px 0 0;
		color: var(--text-muted);
		font-size: 12px;
	}
</style>
