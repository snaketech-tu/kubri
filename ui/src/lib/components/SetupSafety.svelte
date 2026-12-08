<script lang="ts">
	import { onMount } from 'svelte';
	import { backend } from '../api';
	import { t } from '../i18n';
	import { setupDone } from '../setup';
	import { app } from '../state.svelte';
	import Phrase from './Phrase.svelte';

	/** The setup's safety step: read-only production, contexts agents may change, helm, remote access. */
	let helm = $state<string | null | undefined>(undefined);

	const contexts = $derived(app.contexts.map((c) => ({ name: c.name, settings: app.prefs.contextSettingsOf(c.name) })));
	const production = $derived(contexts.filter((c) => c.settings.production));
	const openToChange = $derived(production.filter((c) => !c.settings.readOnly));

	onMount(() => {
		backend.call('helmVersion').then(
			(version) => (helm = version),
			() => (helm = null)
		);
	});

	function set(name: string, change: { readOnly?: boolean; agentWrites?: boolean }) {
		return app.prefs.setContextSettings(name, { ...app.prefs.contextSettingsOf(name), ...change });
	}

	async function allReadOnly() {
		for (const c of openToChange) await set(c.name, { readOnly: true });
	}

	function openRemote() {
		setupDone();
		app.setupStep = null;
		app.remote.open = true;
	}
</script>

<p class="lead">{t('Guard rails Kubri keeps for you. Everything here can be changed per context in the settings.')}</p>

<h3>{t('Production stays read-only')}</h3>
{#if production.length}
	<ul class="rows">
		{#each production as c (c.name)}
			<li>
				<strong>{app.prefs.contextName(c.name)}</strong>
				<label class="inline">
					<input type="checkbox" checked={c.settings.readOnly} onchange={(e) => set(c.name, { readOnly: e.currentTarget.checked })} />
					{t('Read-only')}
				</label>
			</li>
		{/each}
	</ul>
	{#if openToChange.length}
		<p class="hint">
			{t('Read-only turns changes off on these contexts. Turn it off here or in the context settings when you need to change something.')}
			<button class="link" onclick={allReadOnly}>{t('Make all production contexts read-only')}</button>
		</p>
	{/if}
{:else}
	<p class="hint">{t('No context is marked as production. The clusters step marks them.')}</p>
{/if}

<h3>{t('Where AI agents may change things')}</h3>
<p class="note">{t('Agents with the right to change may do so only here, and you confirm each change. Never in production.')}</p>
<ul class="rows">
	{#each contexts as c (c.name)}
		<li class:off={c.settings.production}>
			<strong>{app.prefs.contextName(c.name)}</strong>
			<label class="inline">
				<input
					type="checkbox"
					checked={c.settings.agentWrites && !c.settings.production}
					disabled={c.settings.production}
					onchange={(e) => set(c.name, { agentWrites: e.currentTarget.checked })}
				/>
				{c.settings.production ? t('Never: production') : t('AI agents may change')}
			</label>
		</li>
	{/each}
</ul>

<h3>{t('On this computer')}</h3>
<ul class="facts">
	<li>
		{#if helm === undefined}
			{t('Looking for helm…')}
		{:else if helm}
			<Phrase text={t('helm {version} found: Helm releases can be upgraded and rolled back.')} code={{ version: helm }} />
		{:else}
			{t('helm was not found: Kubri shows Helm releases, but changing them needs helm.')}
			<a href="https://helm.sh/docs/intro/install/">{t('Install helm')}</a>
		{/if}
	</li>
	{#if app.remote.available}
		<li>
			{app.remote.published ? t('Remote access is on.') : t('Remote access is off: no other device reaches this Kubri.')}
			<button class="link" onclick={openRemote}>{t('Remote access…')}</button>
		</li>
	{/if}
</ul>

<style>
	.lead {
		margin: 0 0 12px;
		color: var(--text-muted);
	}
	h3 {
		margin: 18px 0 8px;
		font-size: 13.5px;
	}
	.rows {
		margin: 0;
		padding: 0;
		list-style: none;
		border: 1px solid var(--border);
		border-radius: 10px;
	}
	.rows li {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
		padding: 8px 12px;
	}
	.rows li + li {
		border-top: 1px solid var(--border-subtle);
	}
	.rows li.off {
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
	.note {
		margin: 0 0 8px;
		color: var(--text-muted);
		font-size: 12.5px;
	}
	.facts {
		display: flex;
		flex-direction: column;
		gap: 8px;
		margin: 0;
		padding-left: 18px;
		font-size: 13px;
	}
	.link {
		margin-left: 6px;
		padding: 0;
		border: 0;
		background: none;
		color: var(--accent);
		font-size: 12.5px;
	}
</style>
