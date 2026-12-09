<script lang="ts">
	import { t } from '../i18n';
	import { confirmation } from '../confirm.svelte';
	import { lightDismiss } from '../dismiss';
	import { errorMessage } from '../format';

	let box = $state<HTMLDialogElement>();
	let busy = $state(false);
	let error = $state<string | null>(null);
	const waiting = $derived(confirmation.waiting);

	$effect(() => {
		if (waiting && box && !box.open) {
			error = null;
			box.showModal();
		}
		if (!waiting && box?.open) box.close();
	});

	async function confirm() {
		if (busy) return;
		busy = true;
		error = null;
		try {
			await confirmation.confirm();
		} catch (err) {
			error = err instanceof DOMException && err.name === 'NotAllowedError' ? t('The passkey was not used. Try again.') : errorMessage(err);
		} finally {
			busy = false;
		}
	}
</script>

<!-- A passkey asks for a tap of its own; this is the tap, with what it confirms. -->
<dialog
	{@attach lightDismiss}
	class="dialog"
	aria-labelledby="passkey-title"
	bind:this={box}
	oncancel={(e) => {
		e.preventDefault();
		confirmation.cancel();
	}}
>
	{#if waiting}
		<h2 id="passkey-title">{t('Confirm with your passkey')}</h2>
		<p class="what">{waiting.what}</p>
		<p class="muted">{t('Kubri asks for Face ID, a fingerprint or the PIN of this device before it changes anything, opens a shell or shows the values of Secrets.')}</p>
		{#if error}<p class="error" role="alert">{error}</p>{/if}
		<div class="buttons">
			<button class="secondary" onclick={() => confirmation.cancel()} disabled={busy}>{t('Cancel')}</button>
			<button class="primary" onclick={confirm} disabled={busy}>{t('Confirm')}</button>
		</div>
	{/if}
</dialog>

<style>
	.dialog {
		position: fixed;
		inset: 0;
		z-index: 70;
		width: min(420px, calc(100vw - 32px));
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
		margin: 0 0 10px;
		font-size: 17px;
	}
	p {
		margin: 0 0 10px;
	}
	.what {
		font-size: 15px;
		font-weight: 600;
	}
	.muted {
		color: var(--text-muted);
		font-size: 13px;
	}
	.error {
		color: var(--bad);
		font-size: 13px;
	}
	.buttons {
		display: flex;
		justify-content: flex-end;
		gap: 8px;
		margin-top: 14px;
	}
	.buttons button {
		min-height: 44px;
		padding: 8px 16px;
		border-radius: 8px;
	}
	.primary {
		border: 1px solid var(--accent);
		background: var(--accent);
		color: var(--on-accent);
		font-weight: 600;
	}
	.secondary {
		border: 1px solid var(--border);
		background: var(--surface-1);
	}
	/* On a phone the sheet sits at the bottom, where the thumb is. */
	@media (max-width: 720px) {
		.dialog {
			width: calc(100vw - 16px);
			margin: auto auto calc(8px + env(safe-area-inset-bottom));
		}
	}
</style>
