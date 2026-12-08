<script lang="ts">
	import { onMount } from 'svelte';
	import { t } from '../i18n';
	import { lightDismiss } from '../dismiss';
	import { errorMessage } from '../format';
	import { LOOK_ONLY, countdown, providerName, rightsOf, spacedCode, type RightsChoice } from '../remote';
	import { app } from '../state.svelte';
	import Icon from './Icon.svelte';

	const remote = app.remote;

	let box = $state<HTMLDialogElement>();
	let deny = $state<HTMLButtonElement>();
	let name = $state('');
	let choice = $state<RightsChoice>({ ...LOOK_ONLY });
	let some = $state(false);
	let picked = $state<string[]>([]);
	let busy = $state(false);
	let error = $state<string | null>(null);
	/** The request the user answered, hidden until the next news drops it. */
	let answered = $state<string | null>(null);
	let now = $state(Date.now());

	const request = $derived.by(() => {
		const waiting = remote.state?.status.request;
		return waiting && waiting.id !== answered && waiting.expiresAt > now ? waiting : null;
	});
	const published = $derived(remote.published);
	const named = $derived(name.trim().length > 0 && name.trim().length <= 60);
	const valid = $derived(named && (!some || picked.length > 0));

	// The devices approved before, for the Activity panel.
	onMount(() => void remote.refresh());

	// While remote access is on or its dialog open, a device may ask at any time.
	$effect(() => {
		if (!remote.watching) return;
		return remote.follow();
	});

	$effect(() => {
		if (!request) return;
		const timer = setInterval(() => (now = Date.now()), 1000);
		return () => clearInterval(timer);
	});

	// A new request starts from the safe choice: look only, every context.
	let shown: string | null = null;
	$effect(() => {
		if (!request || request.id === shown) return;
		shown = request.id;
		name = request.name;
		choice = { ...LOOK_ONLY };
		some = false;
		picked = [];
		error = null;
	});

	$effect(() => {
		if (request && box && !box.open) {
			box.showModal();
			// Turning the device away is the safe answer to a stray Enter.
			deny?.focus();
		}
		if (!request && box?.open) box.close();
	});

	async function answer(approve: boolean) {
		if (!request || busy) return;
		const id = request.id;
		busy = true;
		error = null;
		try {
			const approval = approve ? { name: name.trim(), rights: rightsOf({ ...choice, contexts: some ? picked : null }) } : null;
			await remote.answer(id, approval);
			answered = id;
		} catch (err) {
			error = errorMessage(err);
		} finally {
			busy = false;
		}
	}
</script>

<dialog
	{@attach lightDismiss}
	class="dialog"
	aria-labelledby="approve-title"
	bind:this={box}
	oncancel={(e) => {
		e.preventDefault();
		void answer(false);
	}}
>
	{#if request && published}
		<h2 id="approve-title">{t('A new device wants to use Kubri')}</h2>
		<div class="who">
			<span class="icon"><Icon name="phone" size={22} /></span>
			<div>
				<strong>{request.name}</strong>
				<small class:public={published.exposure === 'public'}>
					{published.exposure === 'private'
						? t('Through {provider} as {login}', { provider: providerName(published.provider), login: published.account.login })
						: t('From the internet')}{request.address ? ` · ${request.address}` : ''}
				</small>
			</div>
		</div>

		<div class="code">
			<p>{t('Does the phone show the same code?')}</p>
			<strong>{spacedCode(request.code)}</strong>
			<p>{t('If not, turn it away.')} · {t('{time} left', { time: countdown(request.expiresAt, now) })}</p>
		</div>

		<label class="field">
			<span>{t('Name')}</span>
			<input bind:value={name} maxlength="60" disabled={busy} spellcheck="false" />
		</label>

		<fieldset>
			<legend>{t('Rights')}</legend>
			<label class="choice" class:chosen={!choice.change}>
				<input type="radio" name="remote-rights" checked={!choice.change} onchange={() => (choice.change = false)} disabled={busy} />
				<span>
					<strong>{t('Look only')}</strong>
					<small>{t('Lists, details, YAML, logs and events. The values of Secrets only after Face ID or a fingerprint.')}</small>
				</span>
			</label>
			<label class="choice" class:chosen={choice.change}>
				<input type="radio" name="remote-rights" checked={choice.change} onchange={() => (choice.change = true)} disabled={busy} />
				<span>
					<strong>{t('Look and change')}</strong>
					<small>{t('Restart, scale, delete and shells. Each change is confirmed on the phone.')}</small>
				</span>
			</label>
			{#if choice.change}
				<label class="check">
					<input type="checkbox" bind:checked={choice.protectProduction} disabled={busy} />
					{t('Never change production')}
				</label>
			{/if}
		</fieldset>

		<!-- With one context or none there is nothing to pick from. -->
		{#if app.contexts.length > 1}
			<fieldset>
				<legend>{t('Contexts')}</legend>
				<label class="check">
					<input type="radio" name="remote-contexts" checked={!some} onchange={() => (some = false)} disabled={busy} />
					{t('All ({n})', { n: app.contexts.length })}
				</label>
				<label class="check">
					<input type="radio" name="remote-contexts" checked={some} onchange={() => (some = true)} disabled={busy} />
					{t('Only these:')}
				</label>
				{#if some}
					<div class="contexts">
						{#each app.contexts as context (context.name)}
							<label class="check">
								<input type="checkbox" value={context.name} bind:group={picked} disabled={busy} />
								{app.prefs.contextName(context.name)}
							</label>
						{/each}
					</div>
				{/if}
			</fieldset>
		{/if}

		<p class="muted small">{t('The approval holds for 30 days. Remove the device here at any time to sign it out.')}</p>
		{#if error}<p class="error" role="alert">{error}</p>{/if}
		<div class="buttons">
			<button type="button" class="secondary" bind:this={deny} onclick={() => answer(false)} disabled={busy}>{t('Turn away')}</button>
			<button type="button" class="primary" onclick={() => answer(true)} disabled={busy || !valid}>{t('Approve')}</button>
		</div>
	{/if}
</dialog>

<style>
	.dialog {
		position: fixed;
		inset: 0;
		z-index: 61;
		width: min(540px, calc(100vw - 32px));
		max-height: 92dvh;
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
	.who {
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 10px 12px;
		border-radius: 10px;
		background: var(--surface-2);
	}
	.who .icon {
		display: grid;
		place-items: center;
		width: 40px;
		height: 40px;
		border: 1px solid var(--border);
		border-radius: 10px;
		background: var(--surface-1);
		color: var(--accent-strong);
	}
	.who div {
		display: grid;
		min-width: 0;
	}
	.who small {
		color: var(--text-muted);
		overflow-wrap: anywhere;
	}
	/* Anyone on the internet can ask; the code tells the user's own phone apart. */
	.who small.public {
		color: var(--bad);
	}
	.code {
		margin: 12px 0;
		padding: 12px;
		border: 1px dashed var(--border);
		border-radius: 10px;
		text-align: center;
	}
	.code p {
		margin: 0;
		color: var(--text-muted);
		font-size: 12.5px;
	}
	.code strong {
		display: block;
		margin: 4px 0;
		font-family: var(--mono);
		font-size: 34px;
		letter-spacing: 0.12em;
		font-variant-numeric: tabular-nums;
	}
	.field {
		display: grid;
		gap: 4px;
		margin-bottom: 12px;
		font-size: 12.5px;
		color: var(--text-muted);
	}
	.field input {
		color: var(--text);
		font-size: 14px;
	}
	fieldset {
		display: grid;
		gap: 6px;
		margin: 0 0 12px;
		padding: 0;
		border: none;
	}
	legend {
		margin-bottom: 6px;
		padding: 0;
		color: var(--text-muted);
		font-size: 12.5px;
	}
	.choice {
		display: flex;
		align-items: flex-start;
		gap: 10px;
		padding: 9px 12px;
		border: 1px solid var(--border);
		border-radius: 10px;
		cursor: pointer;
		font-size: 13px;
	}
	.choice.chosen {
		border-color: var(--accent);
		background: color-mix(in srgb, var(--accent) 6%, var(--surface-1));
	}
	.choice input {
		margin-top: 3px;
	}
	.choice small {
		display: block;
		margin-top: 2px;
		color: var(--text-muted);
		font-size: 12.5px;
	}
	.check {
		display: flex;
		align-items: center;
		gap: 8px;
		font-size: 13px;
	}
	.contexts {
		display: grid;
		gap: 4px;
		max-height: 160px;
		overflow: auto;
		padding: 6px 10px;
		border: 1px solid var(--border);
		border-radius: 8px;
	}
	.muted {
		margin: 0;
		color: var(--text-muted);
	}
	.small {
		font-size: 12px;
	}
	.error {
		margin: 10px 0 0;
		padding: 10px 12px;
		border-radius: 8px;
		background: color-mix(in srgb, var(--bad) 10%, transparent);
		color: var(--bad);
		overflow-wrap: anywhere;
	}
	.buttons {
		display: flex;
		justify-content: flex-end;
		gap: 8px;
		margin-top: 14px;
	}
	.buttons button {
		padding: 8px 14px;
		border-radius: 8px;
		white-space: nowrap;
	}
	.secondary {
		border: 1px solid var(--border);
		background: var(--surface-1);
	}
	.primary {
		border: 1px solid var(--accent);
		background: var(--accent);
		color: var(--on-accent);
	}
</style>
