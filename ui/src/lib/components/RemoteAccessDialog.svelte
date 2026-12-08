<script lang="ts">
	import { plural, t } from '../i18n';
	import { lightDismiss } from '../dismiss';
	import { writeClipboard } from '../actions';
	import { backend, type RemoteBlocked, type RemoteDevice, type RemoteExposure, type RemoteReadiness } from '../api';
	import { errorMessage, relative } from '../format';
	import {
		PUBLIC_IDLE_HOURS,
		approvalLeft,
		countdown,
		exposureBadge,
		extendable,
		hostOf,
		problemText,
		providerName,
		rightsText,
		stoppedText
	} from '../remote';
	import { app } from '../state.svelte';
	import Icon from './Icon.svelte';

	const remote = app.remote;

	let box = $state<HTMLDialogElement>();
	let exposure = $state<RemoteExposure>('private');
	/** Whether the provider is ready for the chosen exposure; null while Kubri asks. */
	let readiness = $state<RemoteReadiness | null>(null);
	/** What kept the last start from publishing. */
	let blocked = $state<RemoteBlocked | null>(null);
	let checks = $state(0);
	let busy = $state(false);
	let error = $state<string | null>(null);
	let now = $state(Date.now());

	const published = $derived(remote.published);
	const status = $derived(remote.state?.status);
	const offer = $derived(status?.offer && status.offer.expiresAt > now ? status.offer : null);
	const devices = $derived(status?.devices ?? []);
	const ready = $derived(readiness?.kind === 'ready' ? readiness.account : null);
	const problem = $derived(blocked ?? (readiness?.kind === 'blocked' ? readiness.blocked : null));

	$effect(() => {
		const previous = document.activeElement as HTMLElement | null;
		box?.showModal();
		return () => previous?.focus();
	});

	$effect(() => {
		const timer = setInterval(() => (now = Date.now()), 1000);
		return () => clearInterval(timer);
	});

	// Asks the provider again whenever the choice changes or the user asks to, while Kubri is not
	// published.
	$effect(() => {
		if (published) return;
		const chosen = exposure;
		void checks;
		readiness = null;
		blocked = null;
		let stale = false;
		void remote.check(chosen).then((answer) => {
			if (!stale) readiness = answer;
		});
		return () => {
			stale = true;
		};
	});

	function close() {
		if (!busy) remote.open = false;
	}

	/** Runs `work`, showing what went wrong. */
	async function run(work: () => Promise<void>) {
		busy = true;
		error = null;
		try {
			await work();
		} catch (err) {
			error = errorMessage(err);
		} finally {
			busy = false;
		}
	}

	const start = () =>
		run(async () => {
			blocked = await remote.start(exposure);
		});
	const stop = () => run(() => remote.stop());
	const newCode = () => run(() => remote.offer());

	const remove = (device: RemoteDevice) =>
		run(async () => {
			await remote.remove(device.id);
			app.toast(t('Removed {name}. It is signed out.', { name: device.name }));
		});
	const extend = (device: RemoteDevice) =>
		run(async () => {
			await remote.extend(device.id);
			app.toast(t('{name} is approved for another 30 days', { name: device.name }));
		});

	async function copy(text: string, done: string) {
		try {
			await writeClipboard(text);
			app.toast(done);
		} catch (err) {
			error = errorMessage(err);
		}
	}
</script>

{#snippet problemNote(shown: RemoteBlocked)}
	{@const text = problemText(shown.problem, shown.provider, shown.help)}
	<div class="row warn">
		<Icon name="warning" size={18} />
		<div class="row-text">
			<strong>{text.title}</strong>
			<span>{text.detail}</span>
			{#if text.command}
				<span class="command">
					<code>{text.command}</code>
					<button type="button" class="btn small" onclick={() => copy(text.command ?? '', t('Copied the command'))}>{t('Copy')}</button>
				</span>
			{/if}
		</div>
		{#if text.link}
			{@const link = text.link}
			<button type="button" class="link" onclick={() => backend.openUrl(link.url)}>{link.label}</button>
		{/if}
	</div>
{/snippet}

<dialog
	{@attach lightDismiss}
	class="dialog"
	aria-labelledby="remote-title"
	bind:this={box}
	oncancel={(e) => {
		e.preventDefault();
		close();
	}}
>
	<header>
		<h2 id="remote-title">{t('Remote access')}</h2>
		{#if published}
			{@const badge = exposureBadge(published.exposure)}
			<span class="state" class:danger={badge.danger}><span class="dot"></span>{badge.text}</span>
		{:else}
			<span class="preview">{t('Preview')}</span>
		{/if}
	</header>

	{#if published}
		<div class="pair">
			{#if offer?.qr}
				<figure>
					<svg viewBox="-4 -4 {offer.qr.size + 8} {offer.qr.size + 8}" role="img" aria-label={t('QR code for pairing a new device')} shape-rendering="crispEdges">
						<rect x="-4" y="-4" width={offer.qr.size + 8} height={offer.qr.size + 8} fill="#fff" />
						<path d={offer.qr.path} fill="#000" />
					</svg>
					<figcaption>
						{t('{time} left', { time: countdown(offer.expiresAt, now) })} ·
						<button type="button" class="link" onclick={newCode} disabled={busy}>{t('New code')}</button>
					</figcaption>
				</figure>
			{:else}
				<div class="no-code">
					<button type="button" class="btn" onclick={newCode} disabled={busy}>{t('Show a pairing code')}</button>
				</div>
			{/if}
			<div class="steps">
				<h3>{t('Pair a new device')}</h3>
				<ol>
					{#if published.exposure === 'private'}
						<li>{t('Turn on {provider} on the phone, signed in as {login}.', { provider: providerName(published.provider), login: published.account.login })}</li>
					{/if}
					<li>{t('Scan the code with the phone’s camera.')}</li>
					<li>{t('Approve it here when both screens show the same six digits.')}</li>
				</ol>
			</div>
		</div>
		<div class="address">
			<code>{published.url}</code>
			<button type="button" class="btn" onclick={() => copy(published.url, t('Copied the address'))}>{t('Copy')}</button>
		</div>
		<p class="muted small">{t('Paired devices open this address, or Kubri from their home screen.')}</p>
	{:else}
		<p class="lead">
			{t('Kubri starts a small web server on this computer and makes it reachable through {provider}. A device gets in only after you approve it here.', {
				provider: providerName('tailscale')
			})}
		</p>
		{#if remote.state?.stopped}
			<p class="notice warn">{stoppedText(remote.state.stopped)}</p>
		{/if}
		<fieldset class="choices">
			<legend>{t('How does your phone reach Kubri?')}</legend>
			<label class="choice" class:chosen={exposure === 'private'}>
				<input type="radio" name="remote-exposure" value="private" bind:group={exposure} disabled={busy} />
				<span>
					<strong>{t('Only my devices')}</strong>
					<span class="recommended">{t('Recommended')}</span>
					<small>{t('The phone needs Tailscale, signed in with your account. Kubri is reachable only in your tailnet.')}</small>
				</span>
			</label>
			{#if remote.publicAllowed}
				<label class="choice" class:chosen={exposure === 'public'}>
					<input type="radio" name="remote-exposure" value="public" bind:group={exposure} disabled={busy} />
					<span>
						<strong>{t('Without an app on the phone')}</strong>
						<span class="experimental">{t('Experimental')}</span>
						<small>{t('Through Tailscale Funnel: the phone only opens the address.')}</small>
					</span>
				</label>
			{/if}
		</fieldset>
		{#if exposure === 'public'}
			<div class="alert" role="alert">
				<Icon name="warning" size={18} />
				<div>
					<strong>{t('Kubri’s sign-in page is then on the internet')}</strong>
					<p>
						{t(
							'Anyone who knows the address can open it, and scanners find such addresses within minutes. Only a paired phone with its passkey gets in. For safety every session ends after 10 minutes; the phone then asks for Face ID or its fingerprint again.'
						)}
					</p>
				</div>
			</div>
		{/if}
		<div class="checks" aria-live="polite">
			{#if problem}
				{@render problemNote(problem)}
			{:else if ready}
				<div class="row ok">
					<Icon name="ok" size={18} />
					<div class="row-text">
						<strong>{t('{provider} is ready', { provider: providerName('tailscale') })}</strong>
						<span>{t('Signed in as {login}', { login: ready.login })}</span>
					</div>
				</div>
			{:else}
				<div class="row">
					<Icon name="pending" size={18} />
					<div class="row-text"><span>{t('Asking {provider}…', { provider: providerName('tailscale') })}</span></div>
				</div>
			{/if}
		</div>
		{#if ready}
			<p class="muted small">
				{t('The address will be {host}. Certificate logs are public, so the names of this computer and your tailnet show up there.', { host: ready.host })}
				{#if exposure === 'public'}
					{plural(PUBLIC_IDLE_HOURS, 'The server stops by itself after {n} hour without a device.', 'The server stops by itself after {n} hours without a device.')}
				{/if}
			</p>
		{/if}
	{/if}

	{#if devices.length}
		<section class="devices" aria-label={t('Devices')}>
			<h3>{plural(devices.length, '{n} device', '{n} devices')}</h3>
			<ul>
				{#each devices as device (device.id)}
					<li>
						<Icon name="phone" size={18} />
						<div class="row-text">
							<span class="name">
								{device.name}
								{#if device.online}<span class="online"><span class="dot"></span>{t('connected')}</span>{/if}
							</span>
							<small>
								{rightsText(device.rights)}
								{#if device.lastSeen && !device.online}· {t('last seen {when}', { when: relative(new Date(device.lastSeen).toISOString(), now) })}{/if}
								· {approvalLeft(device, now)}
							</small>
						</div>
						{#if extendable(device, now)}
							<button type="button" class="btn small" onclick={() => extend(device)} disabled={busy}>{t('Extend')}</button>
						{/if}
						<button type="button" class="btn small danger" onclick={() => remove(device)} disabled={busy} aria-label={t('Remove {name}', { name: device.name })}>
							{t('Remove')}
						</button>
					</li>
				{/each}
			</ul>
		</section>
	{/if}

	{#if error}<p class="error" role="alert">{error}</p>{/if}

	<div class="buttons">
		{#if published}
			<button type="button" class="stop" onclick={stop} disabled={busy}>{t('Stop server')}</button>
			<span class="muted small note">
				{published.exposure === 'public'
					? plural(PUBLIC_IDLE_HOURS, 'Stops by itself after {n} hour without a device', 'Stops by itself after {n} hours without a device')
					: t('Runs until you stop it or quit Kubri')}
			</span>
			<button type="button" class="primary" onclick={close} disabled={busy}>{t('Close')}</button>
		{:else}
			<button type="button" class="secondary" onclick={close} disabled={busy}>{t('Cancel')}</button>
			<button type="button" class="secondary" onclick={() => checks++} disabled={busy}>{t('Check again')}</button>
			<button type="button" class="primary" class:danger={exposure === 'public'} onclick={start} disabled={busy || !ready}>
				{exposure === 'public' ? t('Put it on the internet') : t('Start server')}
			</button>
		{/if}
	</div>
	<p class="sr-only" aria-live="polite">{published ? t('Remote access is on at {host}', { host: hostOf(published.url) }) : ''}</p>
</dialog>

<style>
	.dialog {
		position: fixed;
		inset: 0;
		z-index: 51;
		width: min(620px, calc(100vw - 32px));
		max-height: 90dvh;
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
	header {
		display: flex;
		align-items: center;
		gap: 10px;
		margin-bottom: 8px;
	}
	h2 {
		margin: 0;
		font-size: 17px;
	}
	h3 {
		margin: 0 0 8px;
		font-size: 14px;
	}
	.preview,
	.experimental,
	.recommended,
	.state,
	.online {
		display: inline-flex;
		align-items: center;
		gap: 5px;
		padding: 1px 8px;
		border-radius: 999px;
		font-size: 11.5px;
		font-weight: 600;
		white-space: nowrap;
	}
	.preview,
	.experimental {
		background: var(--surface-2);
		color: var(--text-muted);
	}
	.recommended,
	.state,
	.online {
		background: color-mix(in srgb, var(--ok) 14%, var(--surface-1));
		color: var(--ok);
	}
	.state.danger {
		background: color-mix(in srgb, var(--bad) 14%, var(--surface-1));
		color: var(--bad);
	}
	.dot {
		width: 7px;
		height: 7px;
		border-radius: 50%;
		background: currentColor;
	}
	.lead {
		margin: 0 0 14px;
		color: var(--text-muted);
		font-size: 13px;
	}
	.muted {
		color: var(--text-muted);
	}
	.small {
		font-size: 12px;
	}
	p.muted {
		margin: 8px 0 0;
	}
	.choices {
		display: grid;
		gap: 8px;
		margin: 0 0 12px;
		padding: 0;
		border: none;
	}
	legend {
		margin-bottom: 8px;
		padding: 0;
		color: var(--text-muted);
		font-size: 12.5px;
		font-weight: 600;
	}
	.choice {
		display: flex;
		align-items: flex-start;
		gap: 10px;
		padding: 10px 12px;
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
	.alert {
		display: flex;
		gap: 10px;
		margin: 0 0 12px;
		padding: 10px 12px;
		border: 1px solid color-mix(in srgb, var(--bad) 40%, var(--border));
		border-radius: 10px;
		background: color-mix(in srgb, var(--bad) 8%, var(--surface-1));
		color: var(--bad);
		font-size: 13px;
	}
	.alert p {
		margin: 4px 0 0;
		color: var(--text);
	}
	.checks {
		border: 1px solid var(--border);
		border-radius: 10px;
	}
	.row {
		display: flex;
		align-items: flex-start;
		gap: 10px;
		padding: 10px 12px;
		font-size: 13px;
		color: var(--text-muted);
	}
	.row.ok {
		color: var(--ok);
	}
	.row.warn {
		border-radius: 10px;
		background: color-mix(in srgb, var(--warn) 9%, var(--surface-1));
		color: var(--warn);
	}
	.row-text {
		display: grid;
		flex: 1;
		gap: 2px;
		min-width: 0;
		color: var(--text);
	}
	.row-text span,
	.row-text small {
		color: var(--text-muted);
		overflow-wrap: anywhere;
	}
	.command {
		display: flex;
		align-items: center;
		gap: 8px;
		margin-top: 4px;
	}
	code {
		font-family: var(--mono);
		font-size: 12px;
		overflow-wrap: anywhere;
	}
	.link {
		flex: none;
		padding: 0;
		border: none;
		background: none;
		color: var(--accent-strong);
		font-size: 13px;
		font-weight: 600;
	}
	.pair {
		display: grid;
		grid-template-columns: 180px minmax(0, 1fr);
		gap: 18px;
		align-items: start;
		margin: 8px 0 14px;
	}
	figure {
		margin: 0;
		text-align: center;
	}
	figure svg {
		width: 180px;
		height: 180px;
		border: 1px solid var(--border);
		border-radius: 10px;
	}
	figcaption {
		margin-top: 4px;
		color: var(--text-muted);
		font-size: 12px;
		font-variant-numeric: tabular-nums;
	}
	.no-code {
		display: grid;
		place-items: center;
		width: 180px;
		height: 180px;
		border: 1px dashed var(--border);
		border-radius: 10px;
	}
	ol {
		margin: 0;
		padding-left: 20px;
		font-size: 13px;
	}
	li + li {
		margin-top: 6px;
	}
	.address {
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.address code {
		flex: 1;
		min-width: 0;
		padding: 7px 10px;
		border-radius: 8px;
		background: var(--surface-2);
	}
	.devices {
		margin-top: 16px;
	}
	.devices h3 {
		color: var(--text-muted);
		font-size: 12px;
		letter-spacing: 0.04em;
		text-transform: uppercase;
	}
	.devices ul {
		margin: 0;
		padding: 0;
		border: 1px solid var(--border);
		border-radius: 10px;
		list-style: none;
	}
	.devices li {
		display: flex;
		align-items: center;
		gap: 10px;
		margin: 0;
		padding: 9px 12px;
		font-size: 13px;
	}
	.devices li + li {
		border-top: 1px solid var(--border-subtle);
	}
	.name {
		display: flex;
		align-items: center;
		gap: 8px;
		color: var(--text) !important;
		font-weight: 600;
	}
	.notice {
		margin: 0 0 12px;
	}
	.error {
		margin: 12px 0 0;
		padding: 10px 12px;
		border-radius: 8px;
		background: color-mix(in srgb, var(--bad) 10%, transparent);
		color: var(--bad);
		overflow-wrap: anywhere;
	}
	.buttons {
		display: flex;
		align-items: center;
		justify-content: flex-end;
		gap: 8px;
		margin-top: 16px;
	}
	.buttons .note {
		flex: 1;
		text-align: right;
	}
	.buttons button {
		padding: 8px 14px;
		border-radius: 8px;
		white-space: nowrap;
	}
	.secondary,
	.stop {
		border: 1px solid var(--border);
		background: var(--surface-1);
	}
	.stop {
		border-color: color-mix(in srgb, var(--bad) 50%, var(--border));
		color: var(--bad);
	}
	.primary {
		border: 1px solid var(--accent);
		background: var(--accent);
		color: var(--on-accent);
	}
	.primary.danger {
		border-color: var(--bad);
		background: var(--bad);
	}
	.sr-only {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip-path: inset(50%);
		white-space: nowrap;
	}
	@media (max-width: 560px) {
		.pair {
			grid-template-columns: 1fr;
			justify-items: center;
		}
	}
</style>
