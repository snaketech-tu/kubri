<script lang="ts">
	import { callArguments } from '../agents';
	import { backend, type AgentCall } from '../api';
	import { lightDismiss } from '../dismiss';
	import { t } from '../i18n';
	import { app } from '../state.svelte';

	let { onclose }: { onclose: () => void } = $props();

	let box = $state<HTMLDialogElement>();
	let calls = $state<AgentCall[] | null>(null);

	async function refresh() {
		try {
			calls = await backend.agentCalls();
		} catch {
			calls ??= [];
		}
	}

	$effect(() => {
		const previous = document.activeElement as HTMLElement | null;
		box?.showModal();
		return () => previous?.focus();
	});

	// Polls only while the dialog is open.
	$effect(() => {
		void refresh();
		const timer = setInterval(() => void refresh(), 5000);
		return () => clearInterval(timer);
	});

	function time(seconds: number) {
		return new Date(seconds * 1000).toLocaleString();
	}
</script>

<dialog
	{@attach lightDismiss}
	class="dialog"
	aria-label={t('Recent tool calls')}
	bind:this={box}
	oncancel={(e) => {
		e.preventDefault();
		onclose();
	}}
>
	<h2>{t('Recent tool calls')}</h2>
	{#if calls?.length}
		<div class="calls">
			<table>
				<thead>
					<tr><th>{t('When')}</th><th>{t('Tool')}</th><th>{t('Arguments')}</th><th>{t('Context')}</th><th>{t('Result')}</th></tr>
				</thead>
				<tbody>
					{#each calls.slice(0, 50) as call, i (i)}
						<tr>
							<td class="nowrap">{time(call.time)}</td>
							<td><code>{call.tool}</code> <span class="muted">{call.transport}</span></td>
							<td class="args"><code>{callArguments(call.arguments)}</code></td>
							<td>{call.context ? app.prefs.contextName(call.context) : '–'}</td>
							<td class:bad={call.error}>{call.error ?? t('ok, {ms} ms', { ms: call.millis })}</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
	{:else if calls}
		<p class="muted">{t('No agent has called Kubri yet.')}</p>
	{/if}
	<div class="buttons">
		<button type="button" class="primary" onclick={onclose}>{t('Close')}</button>
	</div>
</dialog>

<style>
	.dialog {
		position: fixed;
		inset: 0;
		z-index: 51;
		width: min(860px, calc(100vw - 32px));
		max-height: 88dvh;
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
		margin: 0 0 12px;
		font-size: 17px;
	}
	p {
		margin: 0;
		font-size: 13px;
	}
	.muted {
		color: var(--text-muted);
	}
	code {
		font-family: var(--mono);
	}
	.calls {
		max-height: 60dvh;
		overflow: auto;
		border: 1px solid var(--border);
		border-radius: 8px;
	}
	table {
		width: 100%;
		border-collapse: collapse;
		font-size: 12px;
	}
	th,
	td {
		padding: 5px 10px;
		border-bottom: 1px solid var(--border-subtle);
		text-align: left;
		vertical-align: top;
	}
	th {
		position: sticky;
		top: 0;
		background: var(--surface-2);
		font-weight: 600;
	}
	.nowrap {
		white-space: nowrap;
	}
	.args {
		max-width: 320px;
		overflow-wrap: anywhere;
	}
	td.bad {
		color: var(--bad);
	}
	.buttons {
		display: flex;
		justify-content: flex-end;
		margin-top: 16px;
	}
	.buttons button {
		padding: 8px 14px;
		border-radius: 8px;
	}
	.primary {
		border: 1px solid var(--accent);
		background: var(--accent);
		color: var(--on-accent);
	}
</style>
