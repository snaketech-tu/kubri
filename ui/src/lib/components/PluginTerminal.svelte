<script lang="ts">
	import { t } from '../i18n';
	import { backend, type Plugin, type PluginRun } from '../api';
	import { app } from '../state.svelte';
	import { lightDismiss } from '../dismiss';
	import { mountTerminal, TERMINAL_BACKGROUND } from '../terminal';

	let { plugin, run }: { plugin: Plugin; run: PluginRun } = $props();

	let box = $state<HTMLDialogElement>();
	let element = $state<HTMLDivElement>();
	let status = $state<'starting' | 'running' | 'exited'>('starting');
	let failed = $state(false);

	const title = $derived(plugin.description || plugin.name);
	const subject = $derived.by(() => {
		const t = run.target ?? run.release;
		if (!t) return null;
		return t.namespace ? `${t.namespace}/${t.name}` : t.name;
	});

	// Before the terminal below opens, which then takes the focus.
	$effect(() => {
		const previous = document.activeElement as HTMLElement | null;
		box?.showModal();
		return () => {
			if (previous?.isConnected) previous.focus();
		};
	});

	$effect(() => {
		if (!element) return;
		// Read here, so that a change opens a new terminal: the terminal connects once its fonts are in.
		const [name, request] = [plugin.name, { ...run }];
		return mountTerminal(element, (term) => {
			term.write(`\x1b[2m${t('Starting {name}…', { name })}\x1b[0m\r\n`);
			return backend.openPlugin({ ...request, cols: term.cols, rows: term.rows }, (event) => {
				switch (event.type) {
					case 'ready':
						status = 'running';
						break;
					case 'data':
						term.write(event.data);
						break;
					case 'exit':
						status = 'exited';
						failed = event.message !== null;
						term.write(`\r\n\x1b[2m[${t('{result}. Press Enter or Esc to close.', { result: event.message ?? t('Done') })}]\x1b[0m\r\n`);
						break;
				}
			});
		});
	});

	function close() {
		app.pluginTerminal = null;
	}

	// While it runs, every key belongs to the plugin, Esc too. The terminal stops the keys it
	// handles from bubbling, so this listens before it.
	function onkeydown(e: KeyboardEvent) {
		if (status === 'exited' && (e.key === 'Enter' || e.key === 'Escape')) {
			e.preventDefault();
			e.stopPropagation();
			close();
		} else if (e.key === 'Escape' && !element?.contains(e.target as Node)) {
			// Outside the terminal, as on the Stop button, Esc does nothing: the browser closes a
			// dialog on a second Esc even when the first was refused.
			e.preventDefault();
		}
	}
</script>

<svelte:window onkeydowncapture={onkeydown} />

<!-- Neither Esc nor a click beside it stops a plugin that runs: the Stop button does. Should the
     browser close it all the same, the plugin stops as with the button. -->
<dialog
	{@attach lightDismiss}
	class="window"
	aria-label={title}
	bind:this={box}
	oncancel={(e) => {
		e.preventDefault();
		if (status === 'exited') close();
	}}
	onclose={close}
>
	<header>
		<div class="title">
			<strong>{title}</strong>
			{#if subject}<code>{subject}</code>{/if}
		</div>
		<span class="status" class:running={status === 'running'} class:failed>
			{status === 'running' ? t('Running') : status === 'exited' ? (failed ? t('Failed') : t('Done')) : t('Starting…')}
		</span>
		<button onclick={close} title={status === 'exited' ? t('Close (Enter)') : t('Stop the plugin and close')}>
			{status === 'exited' ? t('Close') : t('Stop')}
		</button>
	</header>
	<div class="screen" style:background={TERMINAL_BACKGROUND}><div class="host" bind:this={element}></div></div>
</dialog>

<style>
	.window::backdrop {
		background: rgb(0 0 0 / 40%);
	}
	.window {
		position: fixed;
		inset: 32px;
		width: auto;
		height: auto;
		max-width: none;
		max-height: none;
		margin: 0;
		padding: 0;
		flex-direction: column;
		border: 1px solid var(--border);
		border-radius: 12px;
		background: var(--surface-1);
		box-shadow: var(--shadow);
		color: var(--text);
		overflow: hidden;
	}
	/* Only while open: a dialog shown as flex would show before it opens. */
	.window[open] {
		display: flex;
	}
	header {
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 10px 16px;
		border-bottom: 1px solid var(--border);
	}
	.title {
		display: flex;
		align-items: baseline;
		gap: 10px;
		min-width: 0;
		flex: 1;
	}
	.title strong {
		white-space: nowrap;
	}
	code {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--text-muted);
		font-family: var(--mono);
		font-size: 12.5px;
	}
	.status {
		font-size: 12.5px;
		color: var(--text-muted);
	}
	.status.running {
		color: var(--ok);
	}
	.status.failed {
		color: var(--bad);
	}
	button {
		padding: 4px 12px;
		border: 1px solid var(--border);
		border-radius: 6px;
		background: var(--surface-2);
		font-size: 12.5px;
	}
	.screen {
		flex: 1;
		min-height: 0;
		padding: 8px 0 8px 12px;
	}
	/* xterm sizes itself to this element, which must not have padding. */
	.host {
		height: 100%;
	}
</style>
