<script lang="ts">
	import { parts, plural, t } from '../i18n';
	import { lightDismiss } from '../dismiss';
	import { backend, type AgentRequest } from '../api';
	import { app } from '../state.svelte';

	let requests = $state<AgentRequest[]>([]);
	let box = $state<HTMLDialogElement>();
	let answering = $state(false);
	let refuse = $state<HTMLButtonElement>();

	const request = $derived(requests[0] ?? null);

	// While agents can connect, ask for changes they wait on. Asking also tells the MCP server
	// that a window is open to confirm them.
	$effect(() => {
		if (!app.prefs.settings.agents.http) {
			requests = [];
			return;
		}
		let stopped = false;
		const poll = async () => {
			try {
				const next = await backend.agentRequests();
				if (!stopped) requests = next;
			} catch {
				// The next poll tries again.
			}
		};
		void poll();
		const timer = setInterval(poll, 2000);
		return () => {
			stopped = true;
			clearInterval(timer);
		};
	});

	$effect(() => {
		if (request && box && !box.open) {
			box.showModal();
			// Refusing is the safe answer to a stray Enter.
			refuse?.focus();
		}
		if (!request && box?.open) box.close();
	});

	async function answer(allow: boolean) {
		if (!request) return;
		answering = true;
		const id = request.id;
		try {
			await backend.answerAgent(id, allow);
		} finally {
			answering = false;
			requests = requests.filter((r) => r.id !== id);
		}
		app.toast(allow ? t('Allowed the change') : t('Refused the change'));
		if (allow) void app.rails.refresh();
	}
</script>

<dialog
	{@attach lightDismiss}
	class="dialog"
	aria-label={t('An AI agent asks to make a change')}
	bind:this={box}
	oncancel={(e) => {
		e.preventDefault();
		void answer(false);
	}}
>
	{#if request}
		{@const settings = app.prefs.contextSettingsOf(request.context)}
		<h2>{request.agent ? t('{name} asks to make a change', { name: request.agent }) : t('An AI agent asks to make a change')}</h2>
		<p class="summary">{request.summary}</p>
		<p class="muted">
			{#each parts(t('On {context}. Nothing happens unless you allow it.')) as part, i (i)}{#if 'text' in part}{part.text}{:else}<strong
						style:color={settings.color || null}>{request.context ? app.prefs.contextName(request.context) : t('the current context')}</strong
					>{#if settings.label}&nbsp;<span class="tag">{settings.label}</span>{/if}{/if}{/each}
		</p>
		<details>
			<summary>{t('Same as kubectl')}</summary>
			<pre>{request.kubectl}</pre>
		</details>
		{#if requests.length > 1}
			<p class="muted small">{plural(requests.length - 1, '{n} more change waits after this one.', '{n} more changes wait after this one.')}</p>
		{/if}
		<div class="buttons">
			<button class="secondary" bind:this={refuse} onclick={() => answer(false)} disabled={answering}>{t('Refuse')}</button>
			<button class="primary" onclick={() => answer(true)} disabled={answering}>{t('Allow')}</button>
		</div>
	{/if}
</dialog>

<style>
	.dialog {
		position: fixed;
		inset: 0;
		z-index: 60;
		width: min(520px, calc(100vw - 32px));
		margin: auto;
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
		margin: 0 0 10px;
	}
	.summary {
		font-size: 15px;
		font-weight: 600;
	}
	.muted {
		color: var(--text-muted);
	}
	.small {
		font-size: 12px;
	}
	.tag {
		padding: 1px 6px;
		border-radius: 4px;
		background: var(--surface-2);
		font-size: 11px;
	}
	details {
		margin: 0 0 12px;
		font-size: 12px;
	}
	pre {
		margin: 6px 0 0;
		padding: 8px 10px;
		border-radius: 6px;
		background: var(--surface-2);
		font-family: var(--mono);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.buttons {
		display: flex;
		justify-content: flex-end;
		gap: 8px;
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
	.secondary {
		border: 1px solid var(--border);
		background: var(--surface-1);
	}
</style>
