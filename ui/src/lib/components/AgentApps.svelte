<script lang="ts">
	import { onMount } from 'svelte';
	import { backend, type AgentAppChange, type AgentAppInfo, type NamedAgent } from '../api';
	import { lightDismiss } from '../dismiss';
	import { errorMessage } from '../format';
	import { t } from '../i18n';
	import { app } from '../state.svelte';
	import Phrase from './Phrase.svelte';

	/** Adds `agent` to the apps on this computer that can use Kubri, after showing what changes. */
	let { agent, url }: { agent: NamedAgent; url: string | null } = $props();

	let apps = $state<AgentAppInfo[] | null>(null);
	let pending = $state<{ info: AgentAppInfo; change: AgentAppChange; remove: boolean } | null>(null);
	let busy = $state(false);
	let box = $state<HTMLDialogElement>();

	const found = $derived((apps ?? []).filter((a) => a.found !== null || a.setUp));
	const missing = $derived((apps ?? []).filter((a) => a.found === null && !a.setUp));

	onMount(() => {
		// Refused where agents would be set up on a server: the snippets below still work.
		backend.call('agentApps').then(
			(list) => (apps = list),
			() => (apps = [])
		);
	});

	$effect(() => {
		if (pending) box?.showModal();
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
			pending = { info, change, remove };
		} catch (err) {
			app.toast(errorMessage(err), 'bad');
		}
	}

	async function confirm() {
		if (!pending) return;
		const { info, remove } = pending;
		busy = true;
		try {
			const done = remove
				? await backend.call('removeAgentApp', { app: info.app })
				: await backend.call('setUpAgentApp', { app: info.app, link: { agent: agent.id, url } });
			apps = (apps ?? []).map((a) => (a.app === done.app ? done : a));
			app.toast(
				remove
					? t('Took Kubri out of {app}', { app: info.name })
					: t('Added Kubri to {app}. Restart {app} to use it.', { app: info.name })
			);
			close();
		} catch (err) {
			app.toast(errorMessage(err), 'bad');
		} finally {
			busy = false;
		}
	}

	function close() {
		box?.close();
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
	{@const { info, change, remove } = pending}
	<dialog
		{@attach lightDismiss}
		class="dialog"
		aria-label={remove ? t('Remove Kubri from {app}', { app: info.name }) : t('Add Kubri to {app}', { app: info.name })}
		bind:this={box}
		onclose={() => (pending = null)}
	>
		<h2>{remove ? t('Remove Kubri from {app}', { app: info.name }) : t('Add Kubri to {app}', { app: info.name })}</h2>
		{#if change.command}
			<p>{t('Kubri runs this command:')}</p>
			<pre>{change.command.join(' ')}</pre>
		{:else if change.file}
			<p>
				<Phrase
					text={remove ? t('Kubri takes its entry out of {file}.') : t('Kubri writes this entry into {file}:')}
					code={{ file: change.file }}
				/>
			</p>
			{#if change.lines.length}
				<pre>{change.lines.join('\n')}</pre>
			{/if}
		{/if}
		<p class="muted small">
			{t('Only the entry named “kubri” changes. Other servers and settings stay as they are.')}
			{#if change.backup}
				<Phrase text={t('The old file is kept as {backup}.')} code={{ backup: change.backup }} />
			{/if}
		</p>
		<div class="buttons">
			<button onclick={close}>{t('Cancel')}</button>
			<button class="primary" disabled={busy} onclick={confirm}>{remove ? t('Remove') : t('Add')}</button>
		</div>
	</dialog>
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
		min-width: 110px;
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
	.dialog {
		position: fixed;
		inset: 0;
		z-index: 51;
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
