<script lang="ts">
	import { untrack } from 'svelte';
	import type { Integration, IntegrationSettings } from '../api';
	import { t } from '../i18n';
	import { modeOf, takesToken, valueFor, type ConfigurableTool, type ToolMode } from '../integration-settings';
	import { session } from '../session.svelte';
	import { app } from '../state.svelte';
	import Phrase from './Phrase.svelte';

	/** Where Kubri finds one tool for the connected context, and for Grafana how it asks it. */
	let { tool, item, onsaved }: { tool: ConfigurableTool; item: Integration | undefined; onsaved: () => void } = $props();

	const EXAMPLES: Record<ConfigurableTool, string> = {
		prometheus: 'http://prometheus.monitoring.svc:9090',
		grafana: 'https://grafana.example.com',
		loki: 'http://loki-gateway.logging.svc'
	};
	const EMPTY: IntegrationSettings = { prometheus: '', grafana: '', grafanaToken: '', loki: '', grafanaLogs: '', labels: '' };

	const context = $derived(app.cluster?.context ?? '');
	const saved = $derived({ ...EMPTY, ...app.contextSettings.integrations });

	// What the settings hold when the form opens; it closes again after saving.
	let mode = $state<ToolMode>(untrack(() => modeOf(saved[tool])));
	let url = $state(untrack(() => (modeOf(saved[tool]) === 'url' ? saved[tool] : '')));
	let logs = $state(untrack(() => saved.grafanaLogs));
	let token = $state('');
	let saving = $state(false);

	/** The core never sends a stored token back, only that there is one. */
	const tokenStored = $derived(saved.grafanaToken !== '');
	// On a Kubri shared by a team, the server's token signs everyone in: only its own settings set it.
	const asksToken = $derived(tool === 'grafana' && mode === 'url' && takesToken(url) && !session.person);
	const MODES = $derived<[ToolMode, string][]>([
		['auto', t('Find in the cluster')],
		['url', t('At a URL')],
		['off', t('Off')]
	]);

	async function save(change: Partial<IntegrationSettings>) {
		saving = true;
		const ok = await app.prefs.setContextSettings(context, { ...app.contextSettings, integrations: { ...saved, ...change } });
		saving = false;
		if (ok) {
			token = '';
			app.toast(t('Saved; looking again'));
			onsaved();
		}
	}

	function submit(e: SubmitEvent) {
		e.preventDefault();
		const change: Partial<IntegrationSettings> = { [tool]: valueFor(mode, url) };
		if (tool === 'grafana') {
			change.grafanaLogs = logs.trim();
			if (token.trim()) change.grafanaToken = token.trim();
		}
		void save(change);
	}
</script>

<form class="tool-settings" onsubmit={submit}>
	<div class="modes" role="radiogroup" aria-label={t('Where Kubri finds {name}', { name: item?.name ?? tool })}>
		{#each MODES as [value, label] (value)}
			<label class:active={mode === value}>
				<input type="radio" name="mode-{tool}" {value} bind:group={mode} />
				{label}
			</label>
		{/each}
	</div>

	{#if mode === 'url'}
		<label>
			<span>URL</span>
			<input bind:value={url} placeholder="e.g. {EXAMPLES[tool]}" spellcheck="false" autocomplete="off" required />
		</label>
		<p class="hint">
			<Phrase text={t('A URL like {url} reaches that Service through the API server.')} code={{ url: 'http://name.namespace.svc:port' }} />
		</p>
	{/if}

	{#if tool === 'grafana' && mode !== 'off'}
		<label>
			<span>{t('Loki data source')}</span>
			<input
				bind:value={logs}
				placeholder={item?.logsSource ? t('Found in Grafana: {name}', { name: item.logsSource }) : t('Found in Grafana, else its default')}
				spellcheck="false"
				autocomplete="off"
			/>
		</label>
		<p class="hint">
			{item?.browserOnly
				? t('Kubri cannot read Grafana’s data sources here. Name the Loki data source, by name or UID, so that logs open in it in Explore.')
				: t('For logs in Explore. Leave it empty unless Kubri picks the wrong one.')}
		</p>
		{#if asksToken}
			<label>
				<span>{t('Token')}</span>
				<span class="token">
					<input
						type="password"
						bind:value={token}
						placeholder={tokenStored ? t('A token is stored; type a new one to replace it') : t('A service account token with the Viewer role')}
						autocomplete="off"
					/>
					{#if tokenStored}
						<button type="button" class="btn" disabled={saving} onclick={() => save({ grafanaToken: '' })}>{t('Remove')}</button>
					{/if}
				</span>
			</label>
			<p class="hint">
				{#if item?.browserOnly === 'certificate'}
					{t('Not used while Grafana asks for a client certificate: Kubri cannot reach it at all then.')}
				{:else}
					{item?.browserOnly === 'signIn' ? t('Grafana asks for a sign-in: a token lets Kubri in.') : ''}
					{t('Lets Kubri list Grafana’s dashboards and find its Loki data source. Kept apart from the settings in a file only you can read, and never shown again; another Grafana URL needs it again.')}
				{/if}
			</p>
		{/if}
	{/if}

	<div class="actions">
		<button class="btn primary" type="submit" disabled={saving || !context}>{saving ? t('Saving…') : t('Save')}</button>
	</div>
</form>

<style>
	.tool-settings {
		display: flex;
		flex-direction: column;
		gap: 8px;
		margin-top: 12px;
		padding-top: 12px;
		border-top: 1px solid var(--border-subtle);
	}
	/* Holds the hidden radio buttons, which would otherwise stretch the page. */
	.modes {
		position: relative;
		display: inline-flex;
		flex-wrap: wrap;
		align-self: flex-start;
		max-width: 100%;
		border: 1px solid var(--border);
		border-radius: 8px;
		overflow: hidden;
	}
	.modes label {
		padding: 5px 12px;
		font-size: 12.5px;
		cursor: pointer;
	}
	.modes label + label {
		border-left: 1px solid var(--border);
	}
	.modes label.active {
		background: var(--accent);
		color: var(--on-accent);
	}
	.modes label:focus-within {
		outline: 2px solid var(--accent);
		outline-offset: -2px;
	}
	.modes input {
		position: absolute;
		opacity: 0;
		pointer-events: none;
	}
	label {
		display: flex;
		flex-direction: column;
		gap: 4px;
		font-size: 12.5px;
	}
	input:not([type='radio']) {
		min-width: 0;
		padding: 6px 8px;
		border: 1px solid var(--border);
		border-radius: 6px;
		background: var(--surface-1);
		color: var(--text);
		font-family: var(--mono);
		font-size: 12px;
	}
	/* Examples, not values: in the text font and lighter, so an empty field does not look filled in. */
	input::placeholder {
		color: color-mix(in srgb, var(--text-muted) 75%, transparent);
		font-family: var(--sans);
		font-style: italic;
	}
	.token {
		display: flex;
		gap: 8px;
	}
	.token input {
		flex: 1;
	}
	.hint {
		margin: -2px 0 2px;
		color: var(--text-muted);
		font-size: 11.5px;
	}
	.hint :global(code) {
		font-family: var(--mono);
	}
	.actions {
		display: flex;
		justify-content: flex-end;
	}
</style>
