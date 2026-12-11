<script lang="ts">
	import { t } from '../i18n';
	import { labelPreview } from '../integration-settings';
	import { app } from '../state.svelte';
	import LabelTemplatesDialog from './LabelTemplatesDialog.svelte';
	import Select from './Select.svelte';

	/** The label names the connected context's logs and dashboards use; a pick is saved at once. */
	let { onsaved }: { onsaved: () => void } = $props();

	let editing = $state(false);
	const context = $derived(app.cluster?.context ?? '');
	const picked = $derived(app.contextSettings.integrations.labels);
	const templates = $derived(app.prefs.settings.labelTemplates);
	const preview = $derived(labelPreview(templates.find((x) => x.name === picked)));

	/** The usual label names, then the templates; one the settings name that is gone stays listed. */
	const options = $derived([
		{ value: '', label: t('Usual: namespace, pod, container') },
		...templates.map((x) => ({ value: x.name, label: x.name })),
		...(picked && !templates.some((x) => x.name === picked) ? [{ value: picked, label: t('{name} (removed)', { name: picked }) }] : [])
	]);

	async function pick(labels: string) {
		const settings = app.contextSettings;
		const ok = await app.prefs.setContextSettings(context, { ...settings, integrations: { ...settings.integrations, labels } });
		if (ok) onsaved();
	}
</script>

<div class="labels">
	<div class="head">
		<strong id="label-names">{t('Label names')}</strong>
		<span class="muted">{t('For logs from Loki and in Grafana, and for Grafana dashboards')}</span>
	</div>
	<div class="row">
		<Select value={picked} {options} onchange={(v: string) => void pick(v)} disabled={!context} aria-labelledby="label-names" />
		<button type="button" class="btn" onclick={() => (editing = true)}>{t('Templates…')}</button>
	</div>
	<dl class="preview" aria-label={t('What a pod’s logs and dashboards ask for')}>
		<dt>{t('Logs')}</dt>
		<dd><code>{preview.logs}</code></dd>
		<dt>{t('Dashboards')}</dt>
		<dd><code>?{preview.dashboard}</code></dd>
	</dl>
</div>

{#if editing}
	<LabelTemplatesDialog
		onclose={(made?: string) => {
			editing = false;
			// The first template made is likely meant for this context.
			if (made && !picked) void pick(made);
		}}
	/>
{/if}

<style>
	.labels {
		padding: 14px 16px;
		border: 1px solid var(--border);
		border-radius: 10px;
		background: var(--surface-1);
	}
	.head {
		display: flex;
		flex-wrap: wrap;
		align-items: baseline;
		gap: 4px 12px;
	}
	.muted {
		color: var(--text-muted);
		font-size: 12.5px;
	}
	.row {
		display: flex;
		gap: 8px;
		align-items: center;
		margin-top: 10px;
	}
	.row :global(.select) {
		flex: 1;
		min-width: 0;
		max-width: 360px;
	}
	.preview {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr);
		gap: 4px 12px;
		margin: 10px 0 0;
		color: var(--text-muted);
		font-size: 12px;
	}
	.preview dd {
		margin: 0;
		overflow-wrap: anywhere;
	}
	code {
		font-family: var(--mono);
		font-size: 11.5px;
	}
</style>
