<script lang="ts">
	import { t } from '../i18n';
	import logo from '../assets/logo.svg';
	import { addDevice, askToPair, pairingProgress, signIn, signInOptions } from '../api/device';
	import { createPasskey, passkeysWork, usePasskey, type CreationOptionsJson } from '../api/webauthn';
	import { guessedName } from '../device';
	import { errorMessage } from '../format';
	import { session } from '../session.svelte';

	/** Where this device stands: signing in, or a step of pairing it with the QR code's token. */
	type Step =
		| { kind: 'sign-in' }
		| { kind: 'name' }
		| { kind: 'waiting'; id: string; code: string }
		| { kind: 'approved'; id: string; options: CreationOptionsJson }
		| { kind: 'denied' }
		| { kind: 'expired' };

	/** How often a device that asked to be added looks whether the computer answered. */
	const POLL_MS = 1000;
	/** Looks in a row without an answer before the page says that the computer does not answer. */
	const UNANSWERED = 5;

	let step = $state<Step>(session.pairing ? { kind: 'name' } : { kind: 'sign-in' });
	let name = $state(guessedName(navigator.userAgent));
	let busy = $state(false);
	let error = $state<string | null>(null);
	/** Whether the computer stopped answering while this device waits for approval. */
	let unreachable = $state(false);
	const works = passkeysWork();
	const named = $derived(name.trim().length > 0 && name.trim().length <= 60);

	/** Runs `work` once at a time, showing what went wrong. */
	async function run(work: () => Promise<void>) {
		if (busy) return;
		busy = true;
		error = null;
		try {
			await work();
		} catch (err) {
			error = passkeyError(err);
		} finally {
			busy = false;
		}
	}

	/** The browser's own words for a passkey that was not used are not helpful. */
	function passkeyError(err: unknown): string {
		if (err instanceof DOMException && err.name === 'NotAllowedError') return t('The passkey was not used. Try again.');
		return errorMessage(err);
	}

	function ask(e: SubmitEvent) {
		e.preventDefault();
		const token = session.pairing;
		if (!token || !named) return;
		void run(async () => {
			const asked = await askToPair(token, name.trim());
			// The token works once; a reload starts with signing in.
			session.pairing = null;
			step = { kind: 'waiting', ...asked };
		});
	}

	// While the computer has not answered, look every second.
	$effect(() => {
		if (step.kind !== 'waiting') return;
		const id = step.id;
		let missed = 0;
		const timer = setInterval(() => {
			pairingProgress(id).then(
				(progress) => {
					missed = 0;
					unreachable = false;
					if (step.kind !== 'waiting' || step.id !== id || progress.state === 'waiting') return;
					step = progress.state === 'approved' ? { kind: 'approved', id, options: progress.options } : { kind: progress.state };
				},
				() => {
					// The next look asks again; after a few, the page says so.
					missed++;
					unreachable = missed >= UNANSWERED;
				}
			);
		}, POLL_MS);
		return () => clearInterval(timer);
	});

	function makePasskey(id: string, options: CreationOptionsJson) {
		void run(async () => {
			await addDevice(id, await createPasskey(options));
			await session.check();
		});
	}

	function signInWithPasskey() {
		void run(async () => {
			await signIn(await usePasskey(await signInOptions()));
			await session.check();
		});
	}
</script>

<div class="page">
	<div class="card">
		<img src={logo} alt="" width="44" height="44" />
		{#if !works}
			<h1>{t('Sign in to Kubri')}</h1>
			<p class="intro">{t('This browser cannot use passkeys here. Open the address in Safari, Chrome or Firefox.')}</p>
		{:else if step.kind === 'sign-in'}
			<h1>{t('Sign in to Kubri')}</h1>
			<p class="intro">{t('Use the passkey this device made when you paired it with your computer.')}</p>
			{#if error}<p class="error" role="alert">{error}</p>{/if}
			<button onclick={signInWithPasskey} disabled={busy}>{busy ? t('Signing in…') : t('Sign in with passkey')}</button>
			<p class="hint">{t('Not paired yet? In Kubri on your computer, open Remote access and scan its code with this device.')}</p>
		{:else if step.kind === 'name'}
			<form onsubmit={ask}>
				<h1>{t('Pair this device')}</h1>
				<p class="intro">{t('Your computer shows a code, and you approve this device there.')}</p>
				<label>
					<span>{t('Name of this device')}</span>
					<input bind:value={name} maxlength="60" disabled={busy} autocomplete="off" spellcheck="false" />
				</label>
				{#if error}<p class="error" role="alert">{error}</p>{/if}
				<button type="submit" disabled={busy || !named}>{t('Ask to pair')}</button>
			</form>
		{:else if step.kind === 'waiting'}
			<h1>{t('Approve it at the computer')}</h1>
			<p class="intro">{t('Check that your computer shows the same code, then approve this device there.')}</p>
			<p class="code" aria-label={step.code}>{step.code.slice(0, 3)}<span class="gap"></span>{step.code.slice(3)}</p>
			{#if unreachable}
				<p class="error" role="alert">{t('Kubri on your computer does not answer. Check that it still runs there; this page keeps asking.')}</p>
			{:else}
				<p class="hint waiting" role="status">{t('Waiting for the computer…')}</p>
			{/if}
		{:else if step.kind === 'approved'}
			{@const { id, options } = step}
			<h1>{t('Approved')}</h1>
			<p class="intro">{t('Now make a passkey for Kubri on this device. Face ID, a fingerprint or the PIN of this device protects it.')}</p>
			{#if error}<p class="error" role="alert">{error}</p>{/if}
			<button onclick={() => makePasskey(id, options)} disabled={busy}>{t('Make a passkey')}</button>
		{:else if step.kind === 'denied'}
			<h1>{t('Not approved')}</h1>
			<p class="intro">{t('The computer turned this device away. Show a new code there to try again.')}</p>
		{:else}
			<h1>{t('The code has expired')}</h1>
			<p class="intro">{t('Show a new code in Remote access on your computer and scan it again.')}</p>
		{/if}
		{#if works && session.exposure === 'public'}
			<p class="hint public">{t('Kubri is on the internet: a session ends after 10 minutes, then sign in again.')}</p>
		{/if}
	</div>
</div>

<style>
	.page {
		display: grid;
		place-items: center;
		min-height: 100vh;
		min-height: 100dvh;
		padding: 24px max(24px, env(safe-area-inset-right)) 24px max(24px, env(safe-area-inset-left));
	}
	.card,
	form {
		display: flex;
		flex-direction: column;
		gap: 14px;
	}
	.card {
		width: min(380px, 100%);
		padding: 32px 28px 24px;
		border: 1px solid var(--border);
		border-radius: 14px;
		background: var(--surface-1);
		box-shadow: var(--shadow);
	}
	img {
		align-self: center;
	}
	h1 {
		margin: 0 0 4px;
		font-size: 19px;
		text-align: center;
		letter-spacing: -0.01em;
	}
	.intro {
		margin: -4px 0 4px;
		font-size: 13.5px;
		line-height: 1.5;
		text-align: center;
		color: var(--text-muted);
	}
	label {
		display: flex;
		flex-direction: column;
		gap: 6px;
		font-size: 13px;
		font-weight: 600;
	}
	label input {
		padding: 10px;
		/* 16px keeps iOS from zooming into the field. */
		font-size: 16px;
		font-weight: 400;
	}
	.code {
		margin: 4px 0;
		font-family: var(--mono);
		font-size: 34px;
		font-weight: 600;
		letter-spacing: 0.08em;
		text-align: center;
	}
	.gap {
		display: inline-block;
		width: 0.5em;
	}
	.error {
		margin: -4px 0 0;
		font-size: 13px;
		color: var(--bad);
	}
	button {
		min-height: 44px;
		padding: 10px 12px;
		border: none;
		border-radius: 8px;
		background: var(--accent);
		color: var(--on-accent);
		font-size: 15px;
		font-weight: 600;
	}
	button:hover:not(:disabled) {
		background: var(--accent-strong);
	}
	button:disabled {
		opacity: 0.6;
		cursor: default;
	}
	.hint {
		margin: 4px 0 0;
		font-size: 12.5px;
		line-height: 1.5;
		text-align: center;
		color: var(--text-muted);
	}
	.public {
		color: var(--bad);
	}
</style>
