<script lang="ts">
	import { t } from '../i18n';
	import type { ContextSettings } from '../api';
	import { app } from '../state.svelte';
	import { plainOptions } from '../select';
	import Select from './Select.svelte';
	import ProductionNamespaces from './ProductionNamespaces.svelte';

	let {
		context,
		namespaces = [],
		onsaved
	}: {
		context: string;
		namespaces?: string[];
		/** Called once a change is saved, with the settings before it; also after the form closed. */
		onsaved?: (before: ContextSettings) => void;
	} = $props();

	/** Accent colors that read well on both light and dark backgrounds. */
	const COLORS: [string, string][] = [
		['#d64545', t('Red')],
		['#e07b24', t('Orange')],
		['#c9a227', t('Yellow')],
		['#1f9d55', t('Green')],
		['#0f9b8e', t('Teal')],
		['#326ce5', t('Blue')],
		['#7c5cff', t('Violet')],
		['#d63f8c', t('Pink')],
		['#6b7280', t('Gray')]
	];

	const current = $derived(app.prefs.contextSettingsOf(context));
	let custom = $state('');

	function save(change: Partial<ContextSettings>) {
		const before = current;
		const done = onsaved;
		void app.prefs.setContextSettings(context, { ...before, ...change }).then((saved) => saved && done?.(before));
	}

	function text(field: 'displayName' | 'label' | 'namespace') {
		return (e: Event & { currentTarget: HTMLInputElement }) => {
			const value = e.currentTarget.value.trim();
			if (value !== current[field]) save({ [field]: value });
		};
	}

	function setProduction(production: boolean) {
		// A production context starts locked and red unless the user already chose otherwise.
		const change: Partial<ContextSettings> = { production };
		if (production && !current.production) {
			change.locked = true;
			if (!current.color) change.color = '#d64545';
			if (!current.label) change.label = t('Production');
		}
		save(change);
	}
</script>

<div class="form">
	<label class="field">
		<span>{t('Display name')}</span>
		<input value={current.displayName} placeholder={context} onchange={text('displayName')} spellcheck="false" />
	</label>
	<label class="field">
		<span>{t('Label')}</span>
		<input value={current.label} placeholder={t('e.g. Staging')} onchange={text('label')} />
	</label>
	<div class="field">
		<span id="color-{context}">{t('Color')}</span>
		<div class="colors" role="radiogroup" aria-labelledby="color-{context}">
			<button
				class="swatch none"
				role="radio"
				aria-checked={!current.color}
				title={t('No color')}
				aria-label={t('No color')}
				onclick={() => save({ color: '' })}
			></button>
			{#each COLORS as [hex, name] (hex)}
				<button
					class="swatch"
					role="radio"
					aria-checked={current.color === hex}
					title={name}
					aria-label={name}
					style:--swatch={hex}
					onclick={() => save({ color: hex })}
				></button>
			{/each}
			<input
				class="custom"
				aria-label={t('Custom color')}
				placeholder={t('#rrggbb')}
				value={COLORS.some(([hex]) => hex === current.color) ? custom : current.color}
				oninput={(e) => (custom = e.currentTarget.value)}
				onchange={(e) => {
					const value = e.currentTarget.value.trim();
					if (/^#[0-9a-f]{6}$/i.test(value)) save({ color: value.toLowerCase() });
					else if (value) app.toast(t('Colors look like #326ce5'), 'bad');
				}}
				spellcheck="false"
			/>
		</div>
	</div>
	<label class="field">
		<span>{t('Namespace after connecting')}</span>
		{#if namespaces.length}
			<Select
				value={current.namespace}
				options={[
					{ value: '', label: t('All namespaces') },
					...plainOptions(current.namespace && !namespaces.includes(current.namespace) ? [...namespaces, current.namespace] : namespaces)
				]}
				onchange={(value) => value !== current.namespace && save({ namespace: value })}
			/>
		{:else}
			<input value={current.namespace} placeholder={t('All namespaces')} onchange={text('namespace')} spellcheck="false" />
		{/if}
	</label>
	<label class="field">
		<span>{t('Only these namespaces')}</span>
		<input
			value={current.namespaces.join(', ')}
			placeholder={t('All namespaces, e.g. shop, payments')}
			onchange={(e) => {
				const list = [...new Set(e.currentTarget.value.split(/[\s,]+/).filter(Boolean))];
				if (list.join() !== current.namespaces.join()) save({ namespaces: list });
			}}
			spellcheck="false"
		/>
	</label>
	<label class="field">
		<span>{t('Or namespaces labeled')}</span>
		<input
			value={current.namespaceSelector}
			placeholder={t('e.g. team=shop')}
			disabled={current.namespaces.length > 0}
			onchange={(e) => {
				const value = e.currentTarget.value.trim();
				if (value !== current.namespaceSelector) save({ namespaceSelector: value });
			}}
			spellcheck="false"
		/>
	</label>
	<p class="note">{t('Lists across all namespaces then show only these, which also works when you may not list every namespace.')}</p>
	<label class="check">
		<input type="checkbox" checked={current.production} onchange={(e) => setProduction(e.currentTarget.checked)} />
		<span>
			<strong>{t('Production')}</strong>
			<small>{t('A red stripe and a badge show it, and deleting asks you to type the name.')}</small>
		</span>
	</label>
	{#if !current.production}
		<ProductionNamespaces {context} {namespaces} />
		<p class="note">{t('Like a production context, only there: a red marker, typed names before deleting, and no changes by AI agents.')}</p>
	{/if}
	<label class="check">
		<input type="checkbox" checked={current.locked} onchange={(e) => save({ locked: e.currentTarget.checked })} />
		<span>
			<strong>{t('Start locked')}</strong>
			<small>{t('Read-only until you unlock it, for 15 minutes at a time.')}</small>
		</span>
	</label>
	<label class="check">
		<input type="checkbox" checked={current.readOnly} onchange={(e) => save({ readOnly: e.currentTarget.checked })} />
		<span>
			<strong>{t('Read-only')}</strong>
			<small>{t('Kubri never changes this cluster until you turn this off.')}</small>
		</span>
	</label>
	<label class="check">
		<input
			type="checkbox"
			checked={current.agentWrites && !current.production}
			disabled={current.production}
			onchange={(e) => save({ agentWrites: e.currentTarget.checked })}
		/>
		<span>
			<strong>{t('AI agents may change it')}</strong>
			<small>
				{#if current.production}
					{t('Never on a production context: agents only read here.')}
				{:else}
					{t('Agents connected over MCP may scale, restart, set images and delete here. You allow each change in Kubri.')}
					{#if current.productionNamespaces?.length || current.productionLabels?.length}{t('Never in its production namespaces.')}{/if}
				{/if}
			</small>
		</span>
	</label>
	<label class="check">
		<input type="checkbox" checked={current.manualCheck} onchange={(e) => save({ manualCheck: e.currentTarget.checked })} />
		<span>
			<strong>{t('Check only when asked')}</strong>
			<small>{t('The Clusters page does not check it on its own, as for a cluster behind a VPN or a sign-in.')}</small>
		</span>
	</label>
</div>

<style>
	.form {
		display: grid;
		gap: 12px;
	}
	.field {
		display: grid;
		gap: 5px;
		font-size: 12px;
		color: var(--text-muted);
	}
	.field input {
		font-size: 13px;
	}
	.note {
		margin: -6px 0 0;
		color: var(--text-muted);
		font-size: 12px;
	}
	.colors {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 6px;
	}
	.swatch {
		width: 22px;
		height: 22px;
		padding: 0;
		border-radius: 50%;
		border: 2px solid var(--surface-1);
		background: var(--swatch);
		box-shadow: 0 0 0 1px var(--border);
	}
	.swatch.none {
		background: linear-gradient(135deg, var(--surface-1) 45%, var(--bad) 45% 55%, var(--surface-1) 55%);
	}
	.swatch[aria-checked='true'] {
		box-shadow: 0 0 0 2px var(--text);
	}
	.custom {
		width: 86px;
		font-family: var(--mono);
		font-size: 12px;
	}
	.check {
		display: grid;
		grid-template-columns: auto 1fr;
		gap: 8px;
		align-items: start;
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
</style>
