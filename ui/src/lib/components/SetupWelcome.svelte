<script lang="ts">
	import { languageSetting, LANGUAGES, setLanguage, systemLanguage, t, type LanguageSetting } from '../i18n';
	import { keepStep } from '../setup';
	import type { Scheme } from '../skin';
	import { app } from '../state.svelte';

	/** The first step: what Kubri is, and its language, chosen first since changing it starts the UI again. */
	let { step }: { step: number } = $props();

	const choices = $derived<{ value: LanguageSetting; label: string }[]>([
		{ value: 'system', label: t('Like the system') },
		...LANGUAGES
	]);
	const chosen = languageSetting();

	const schemes = $derived<{ value: Scheme; label: string }[]>([
		{ value: null, label: t('Like the system') },
		{ value: 'light', label: t('Light') },
		{ value: 'dark', label: t('Dark') }
	]);

	function pick(value: LanguageSetting) {
		if (value === chosen) return;
		// The UI starts again in the new language and goes on at this step.
		keepStep(step);
		setLanguage(value);
	}
</script>

<p class="lead">
	{t('Kubri shows your Kubernetes clusters, by keyboard or mouse. This takes a minute, and you can skip any step.')}
</p>

<fieldset>
	<legend>{t('Language')}</legend>
	<div class="choices">
		{#each choices as choice (choice.value)}
			<label class:chosen={choice.value === chosen}>
				<input type="radio" name="language" value={choice.value} checked={choice.value === chosen} onchange={() => pick(choice.value)} />
				<span>{choice.label}</span>
				{#if choice.value === 'system'}<small>{LANGUAGES.find((l) => l.value === systemLanguage(navigator.languages))?.label}</small>{/if}
			</label>
		{/each}
	</div>
	<p class="note">{t('Kubri starts again in the new language and goes on here.')}</p>
</fieldset>

<fieldset>
	<legend>{t('Appearance')}</legend>
	<div class="choices">
		{#each schemes as choice (choice.value)}
			<label class:chosen={choice.value === app.appearance.scheme}>
				<input
					type="radio"
					name="scheme"
					checked={choice.value === app.appearance.scheme}
					onchange={() => app.appearance.setScheme(choice.value)}
				/>
				<span>{choice.label}</span>
			</label>
		{/each}
	</div>
</fieldset>

<style>
	.lead {
		margin: 0 0 22px;
		color: var(--text-muted);
	}
	fieldset {
		margin: 0 0 22px;
		padding: 0;
		border: 0;
	}
	legend {
		margin: 0 0 8px;
		font-weight: 600;
	}
	.choices {
		display: flex;
		flex-wrap: wrap;
		gap: 10px;
	}
	label {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 10px 14px;
		border: 1px solid var(--border);
		border-radius: 10px;
		cursor: pointer;
	}
	label.chosen {
		border-color: var(--accent);
		box-shadow: 0 0 0 1px var(--accent);
	}
	label:focus-within {
		outline: 2px solid var(--accent);
		outline-offset: 2px;
	}
	small {
		color: var(--text-muted);
	}
	.note {
		margin: 10px 0 0;
		color: var(--text-muted);
		font-size: 12px;
	}
</style>
