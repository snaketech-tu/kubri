<script lang="ts">
	import { isTauri } from '@tauri-apps/api/core';
	import { onMount } from 'svelte';
	import { backend } from '../api';
	import { t } from '../i18n';
	import { CHECK_AT_MOST, reach, STALE_MS } from '../reach.svelte';
	import { productionByName } from '../setup';
	import { openDemo } from '../start';
	import { app } from '../state.svelte';
	import LocalClusterDialog from './LocalClusterDialog.svelte';
	import Phrase from './Phrase.svelte';

	/** The setup's cluster step: the contexts Kubri found, whether they answer, and which are production. */
	let localAllowed = $state(false);
	let localOpen = $state(false);

	const contexts = $derived(app.contexts);
	const suggested = $derived(productionByName(contexts.map((c) => c.name)).filter((name) => !app.prefs.contextSettingsOf(name).production));

	onMount(() => {
		void check();
		backend.call('localClusters').then(
			(clusters) => (localAllowed = clusters.allowed),
			() => (localAllowed = false)
		);
	});

	function check(fresh = false) {
		return reach.refresh(
			contexts.slice(0, CHECK_AT_MOST).map((c) => c.name),
			fresh ? 0 : STALE_MS
		);
	}

	function reached(name: string): { text: string; tone: 'ok' | 'bad' | 'muted' } {
		if (!Object.hasOwn(reach.of, name)) return { text: t('Checking…'), tone: 'muted' };
		const known = reach.of[name];
		return { text: known.summary, tone: known.reachable ? 'ok' : 'bad' };
	}

	function setProduction(name: string, production: boolean) {
		return app.prefs.setContextSettings(name, { ...app.prefs.contextSettingsOf(name), production });
	}

	async function markSuggested() {
		for (const name of suggested) await setProduction(name, true);
	}
</script>

<p class="lead">
	{t('Kubri reads your clusters from the kubeconfig, as kubectl does. Mark the production clusters: Kubri shows them in red, asks you to type the name before risky actions, and AI agents never change them.')}
</p>

{#if contexts.length}
	<div class="head">
		<h3>{t('Found in the kubeconfig')}</h3>
		<button class="link" onclick={() => check(true)}>{t('Check again')}</button>
	</div>
	<ul class="contexts">
		{#each contexts as context (context.name)}
			{@const shown = reached(context.name)}
			{@const production = app.prefs.contextSettingsOf(context.name).production}
			<li>
				<div class="who">
					<strong>
						{app.prefs.contextName(context.name)}
						{#if production}<span class="badge">{t('Production')}</span>{/if}
					</strong>
					<code>{context.server ?? context.cluster ?? ''}</code>
				</div>
				<span class="state {shown.tone}">{shown.text}</span>
				<label class="inline">
					<input type="checkbox" checked={production} onchange={(e) => setProduction(context.name, e.currentTarget.checked)} />
					{t('Production')}
				</label>
			</li>
		{/each}
	</ul>
	{#if suggested.length}
		<p class="hint">
			<Phrase text={t('By their names, these may be production: {names}.')} strong={{ names: suggested.join(', ') }} />
			<button class="link" onclick={markSuggested}>{t('Mark them as production')}</button>
		</p>
	{/if}
{:else}
	<p class="hint">{t('Kubri found no clusters in a kubeconfig yet.')}</p>
{/if}

<h3>{t('Missing a cluster?')}</h3>
<div class="actions">
	<button onclick={() => (app.kubeconfigFilesOpen = isTauri() ? true : 'copy')}>
		{isTauri() ? t('Load kubeconfig file…') : t('Add contexts from a file…')}
	</button>
	{#if localAllowed}<button onclick={() => (localOpen = true)}>{t('Start a cluster…')}</button>{/if}
	<button onclick={openDemo}>{t('Open the demo')}</button>
</div>
{#if localOpen}<LocalClusterDialog onclose={() => (localOpen = false)} />{/if}

<style>
	.lead {
		margin: 0 0 18px;
		color: var(--text-muted);
	}
	.head {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
	}
	h3 {
		margin: 18px 0 8px;
		font-size: 13.5px;
	}
	.contexts {
		margin: 0;
		padding: 0;
		list-style: none;
		border: 1px solid var(--border);
		border-radius: 10px;
	}
	.contexts li {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 12px;
		padding: 10px 12px;
	}
	.contexts li + li {
		border-top: 1px solid var(--border-subtle);
	}
	.who {
		display: flex;
		flex: 1 1 220px;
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
		border: 1px solid var(--bad);
		border-radius: 6px;
		color: var(--bad);
		font-size: 10.5px;
		font-weight: 600;
		text-transform: uppercase;
	}
	.state {
		flex: 0 1 200px;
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
	.inline {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		font-size: 12.5px;
	}
	.hint {
		margin: 10px 0 0;
		padding: 10px 12px;
		border-radius: 8px;
		background: var(--surface-2);
		color: var(--text-muted);
		font-size: 12.5px;
	}
	.link {
		padding: 0;
		border: 0;
		background: none;
		color: var(--accent);
		font-size: 12.5px;
	}
	.hint .link {
		margin-left: 6px;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
	}
	.actions button {
		padding: 7px 14px;
		border: 1px solid var(--border);
		border-radius: 8px;
		background: var(--surface-1);
	}
</style>
