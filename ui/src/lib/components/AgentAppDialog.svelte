<script lang="ts">
	import { backend, type AgentAppChange, type AgentAppInfo, type AgentLink } from '../api';
	import { lightDismiss } from '../dismiss';
	import { errorMessage } from '../format';
	import { t } from '../i18n';
	import { app } from '../state.svelte';
	import Phrase from './Phrase.svelte';

	/**
	 * Shows what adding Kubri to an app as `link`, or taking it out without one, changes, and does
	 * it once confirmed; `onclose` gets the app as it is then, or null when nothing changed.
	 */
	let {
		info,
		change,
		link,
		onclose
	}: { info: AgentAppInfo; change: AgentAppChange; link: AgentLink | null; onclose: (done: AgentAppInfo | null) => void } = $props();

	let busy = $state(false);
	let box = $state<HTMLDialogElement>();
	let done: AgentAppInfo | null = null;
	const title = $derived(link ? t('Add Kubri to {app}', { app: info.name }) : t('Remove Kubri from {app}', { app: info.name }));

	$effect(() => {
		box?.showModal();
	});

	async function confirm() {
		busy = true;
		try {
			done = link
				? await backend.call('setUpAgentApp', { app: info.app, link })
				: await backend.call('removeAgentApp', { app: info.app });
			app.toast(
				link
					? t('Added Kubri to {app}. Restart {app} to use it.', { app: info.name })
					: t('Took Kubri out of {app}', { app: info.name })
			);
			box?.close();
		} catch (err) {
			app.toast(errorMessage(err), 'bad');
		} finally {
			busy = false;
		}
	}
</script>

<dialog {@attach lightDismiss} class="dialog" aria-label={title} bind:this={box} onclose={() => onclose(done)}>
	<h2>{title}</h2>
	{#if change.command}
		<p>{t('Kubri runs this command:')}</p>
		<pre>{change.command.join(' ')}</pre>
	{:else if change.file}
		<p>
			<Phrase
				text={link ? t('Kubri writes this entry into {file}:') : t('Kubri takes its entry out of {file}.')}
				code={{ file: change.file }}
			/>
		</p>
		{#if change.lines.length}
			<pre>{change.lines.join('\n')}</pre>
		{/if}
	{/if}
	<p class="muted">
		{t('Only the entry named “kubri” changes. Other servers and settings stay as they are.')}
		{#if change.backup}
			<Phrase text={t('The old file is kept as {backup}.')} code={{ backup: change.backup }} />
		{/if}
	</p>
	<div class="buttons">
		<button onclick={() => box?.close()}>{t('Cancel')}</button>
		<button class="primary" disabled={busy} onclick={confirm}>{link ? t('Add') : t('Remove')}</button>
	</div>
</dialog>

<style>
	.dialog {
		position: fixed;
		inset: 0;
		z-index: 60;
		width: min(600px, calc(100vw - 32px));
		max-height: 85dvh;
		margin: auto;
		overflow: auto;
		padding: 20px 22px;
		border: 1px solid var(--border);
		border-radius: 12px;
		background: var(--surface-1);
		box-shadow: var(--shadow);
		color: var(--text);
	}
	.dialog::backdrop {
		background: rgb(16 21 34 / 45%);
	}
	h2 {
		margin: 0 0 10px;
		font-size: 17px;
	}
	p {
		margin: 0 0 10px;
	}
	.muted {
		color: var(--text-muted);
		font-size: 12px;
	}
	pre {
		margin: 0 0 12px;
		padding: 10px 12px;
		overflow: auto;
		border: 1px solid var(--border-subtle);
		border-radius: 8px;
		background: var(--surface-2);
		font-family: var(--mono);
		font-size: 12px;
		white-space: pre-wrap;
		word-break: break-all;
	}
	.dialog :global(code) {
		font-family: var(--mono);
		word-break: break-all;
	}
	.buttons {
		display: flex;
		justify-content: flex-end;
		gap: 8px;
		margin-top: 14px;
	}
	.buttons button {
		padding: 8px 14px;
		border: 1px solid var(--border);
		border-radius: 8px;
		background: var(--surface-1);
	}
	.buttons .primary {
		border-color: var(--accent);
		background: var(--accent);
		color: var(--on-accent);
	}
</style>
