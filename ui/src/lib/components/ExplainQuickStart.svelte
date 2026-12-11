<script lang="ts">
	import { backend, type ExplainClis, type ExplainProvider } from '../api';
	import { foundClis, providerName } from '../explain';
	import { t } from '../i18n';
	import { app } from '../state.svelte';
	import Phrase from './Phrase.svelte';

	/** Called once Explain uses the tool picked, to gather the prompt again for it. */
	let { onpicked }: { onpicked: () => void } = $props();

	let clis = $state<ExplainClis | null>(null);
	let picking = $state(false);
	const found = $derived(foundClis(clis));

	$effect(() => {
		backend.call('explainClis').then(
			(answer) => (clis = answer),
			() => {}
		);
	});

	async function use(provider: ExplainProvider) {
		picking = true;
		// The core brings back the model this tool had, if it was used before.
		const ok = await app.prefs.setExplainSettings({ ...app.prefs.settings.explain, provider, model: '', baseUrl: '' });
		picking = false;
		if (ok) onpicked();
	}
</script>

{#if found.length}
	<div class="offer">
		<p>
			{#if found.length === 1}
				<Phrase text={t('Kubri found {name} on this computer. Explain can use it with the account you signed in with there, without an API key.')} strong={{ name: providerName(found[0]) }} />
			{:else}
				{t('Kubri found Claude Code and Codex on this computer. Explain can use either with the account you signed in with there, without an API key.')}
			{/if}
		</p>
		<div class="buttons">
			{#each found as provider (provider)}
				<button class="primary" disabled={picking} onclick={() => use(provider)}>{t('Use {name}', { name: providerName(provider) })}</button>
			{/each}
		</div>
	</div>
{/if}

<style>
	.offer {
		margin-bottom: 10px;
	}
	.offer p {
		margin: 0 0 8px;
	}
	.buttons {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
	}
	.primary {
		padding: 5px 10px;
		border: 1px solid var(--accent);
		border-radius: 6px;
		background: var(--accent);
		color: var(--on-accent);
	}
	.primary:disabled {
		opacity: 0.5;
	}
</style>
