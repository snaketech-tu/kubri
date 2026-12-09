<script lang="ts">
	import { forwardsHealth } from '../forward-url';
	import { footerHints } from '../hints';
	import { plural, t } from '../i18n';
	import { keyFromLabel } from '../menu';
	import { remoteChip } from '../remote';
	import { roving } from '../roving';
	import { app } from '../state.svelte';
	import Icon from './Icon.svelte';

	const hints = $derived(footerHints(app));
	const forwardTone = $derived(forwardsHealth(app.forwards));

	/** Where typing goes to the element, as in fields, the YAML editor and terminals (xterm types into a textarea). */
	const TYPING = 'input, textarea, select, [role="combobox"], .cm-editor, [contenteditable="true"]';

	/**
	 * Plays a hint's key, so that the hints work as buttons too. The key goes to the window, where
	 * the views take it wherever the focus is. Only Tab into the inspector starts from the focus,
	 * which must be on the page: anything outside the inspector, such as a tab above the list or
	 * this hint, and a field or editor in it, lets it go first.
	 */
	function press(key: string) {
		const init = keyFromLabel(key);
		if (!init) return;
		const focused = document.activeElement;
		if (init.key === 'Tab' && focused instanceof HTMLElement && (!focused.closest('[data-inspector]') || focused.closest(TYPING))) focused.blur();
		window.dispatchEvent(new KeyboardEvent('keydown', { ...init, bubbles: true, cancelable: true }));
	}

	/** Keeps the focus where it is, so that the keys work on the list after a click. */
	const keepFocus = (e: MouseEvent) => e.preventDefault();
</script>

<footer>
	<span class="status" class:live={app.cluster && !app.connecting && !app.snapshot} role="status">
		<span class="dot"></span>
		{app.connectingText
			? app.connectingText
			: app.snapshot
				? t('Snapshot · {name}', { name: app.snapshot.file ?? app.snapshot.context })
				: app.cluster
					? t('Live · {name}', { name: app.prefs.contextName(app.cluster.context) })
					: t('Not connected')}
	</span>
	{#if app.remote.published}
		<button class="remote" class:danger={app.remote.published.exposure === 'public'} onclick={() => (app.remote.open = true)} title={t('Remote access…')}>
			<Icon name="phone" size={13} />
			{remoteChip(app.remote.published.exposure, app.remote.online.map((d) => d.name))}
		</button>
	{/if}
	{#if app.forwards.length}
		{@const failing = app.forwards.filter((f) => f.error).length}
		<button
			class="forwards {forwardTone}"
			onclick={() => app.showPortForwards()}
			title={failing
				? plural(failing, '{n} port-forward has an error. Show the port-forwards.', '{n} port-forwards have an error. Show the port-forwards.')
				: t('Show the port-forwards')}
		>
			<Icon name="forward" size={13} />
			{plural(app.forwards.length, '{n} forward', '{n} forwards')}
		</button>
	{/if}
	{#if app.releases.latest}
		{@const release = app.releases.latest}
		<span class="release">
			<button
				onclick={() => (app.updateOpen = true)}
				title={release.installable ? t('Update Kubri to {version}', { version: release.version }) : t('See what changed and where to download it')}
			>
				{t('Kubri {version} is out', { version: release.version })}{release.installable ? ` · ${t('Update')}` : ''}
			</button>
			<button class="close" onclick={() => app.releases.dismiss()} aria-label={t('Hide until the next release')}>×</button>
		</span>
	{/if}
	<span class="hints" data-tour="keys" role="toolbar" aria-label={t('Keyboard shortcuts')} {@attach roving({ items: ':scope > button', orientation: 'horizontal' })}>
		{#each hints as [key, label], i (key + i)}
			{#if keyFromLabel(key)}
				<button onclick={() => press(key)} onmousedown={keepFocus} title="{label} ({key})"><kbd>{key}</kbd>{label}</button>
			{:else}
				<span><kbd>{key}</kbd>{label}</span>
			{/if}
		{/each}
	</span>
</footer>

<style>
	footer {
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 4px 16px;
		border-top: 1px solid var(--border);
		background: var(--surface-1);
		font-size: 12px;
		color: var(--text-muted);
	}
	.status {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		flex: none;
		white-space: nowrap;
	}
	.remote {
		display: inline-flex;
		align-items: center;
		gap: 5px;
		flex: none;
		padding: 1px 10px;
		border: 1px solid color-mix(in srgb, var(--ok) 40%, var(--border));
		border-radius: 999px;
		background: color-mix(in srgb, var(--ok) 10%, var(--surface-1));
		color: var(--ok);
		font: inherit;
		font-weight: 600;
		white-space: nowrap;
	}
	.remote.danger {
		border-color: color-mix(in srgb, var(--bad) 45%, var(--border));
		background: color-mix(in srgb, var(--bad) 10%, var(--surface-1));
		color: var(--bad);
	}
	.forwards {
		display: inline-flex;
		align-items: center;
		gap: 5px;
		flex: none;
		padding: 1px 10px;
		border: 1px solid var(--border);
		border-radius: 999px;
		background: var(--surface-1);
		color: var(--text-muted);
		font: inherit;
		font-weight: 600;
		white-space: nowrap;
	}
	.forwards:hover {
		color: var(--text);
		background: var(--surface-2);
	}
	.forwards.warn {
		border-color: color-mix(in srgb, var(--warn) 45%, var(--border));
		background: color-mix(in srgb, var(--warn) 10%, var(--surface-1));
		color: var(--warn);
	}
	.forwards.bad {
		border-color: color-mix(in srgb, var(--bad) 45%, var(--border));
		background: color-mix(in srgb, var(--bad) 10%, var(--surface-1));
		color: var(--bad);
	}
	.forwards.warn:hover {
		background: color-mix(in srgb, var(--warn) 18%, var(--surface-1));
	}
	.forwards.bad:hover {
		background: color-mix(in srgb, var(--bad) 18%, var(--surface-1));
	}
	.release {
		display: inline-flex;
		align-items: center;
		flex: none;
		border: 1px solid color-mix(in srgb, var(--accent) 40%, var(--border));
		border-radius: 999px;
		background: color-mix(in srgb, var(--accent) 8%, var(--surface-1));
	}
	.release button {
		padding: 1px 4px 1px 10px;
		border: none;
		background: none;
		color: var(--accent);
		font: inherit;
		font-weight: 600;
		cursor: pointer;
	}
	.release .close {
		padding: 1px 9px 1px 4px;
		color: var(--text-muted);
		font-weight: 400;
	}
	.status .dot {
		width: 7px;
		height: 7px;
		border-radius: 50%;
		background: var(--text-muted);
	}
	.status.live {
		color: var(--ok);
	}
	.status.live .dot {
		background: var(--ok);
	}
	.hints {
		display: flex;
		flex-wrap: wrap;
		justify-content: flex-end;
		gap: 2px 4px;
		margin-left: auto;
		min-width: 0;
	}
	.hints > * {
		display: inline-flex;
		align-items: center;
		padding: 2px 6px;
		border: 1px solid transparent;
		border-radius: 6px;
		background: none;
		color: inherit;
		font-size: 12px;
	}
	.hints > button:hover {
		border-color: var(--border);
		background: var(--surface-2);
		color: var(--text);
	}
	kbd,
	kbd {
		margin-right: 5px;
		padding: 0 5px;
		border: 1px solid var(--border);
		border-radius: 4px;
		background: var(--surface-2);
		font-family: var(--mono);
		font-size: 11px;
		color: var(--text);
	}

	@media (max-width: 900px) {
		/* Keys beyond the first few stay in the help. */
		.hints > :nth-child(n + 6):not(:last-child) {
			display: none;
		}
	}
	@media (max-width: 720px) {
		/* A long context name and the chips take two lines rather than leave the screen. */
		footer {
			order: 4;
			flex-wrap: wrap;
			row-gap: 4px;
		}
		.status {
			flex: 0 1 auto;
			min-width: 0;
			white-space: normal;
			overflow-wrap: anywhere;
		}
		.hints {
			display: none;
		}
	}
	/* Keys mean nothing on a touch screen without a keyboard. */
	@media (hover: none) and (pointer: coarse) {
		.hints {
			display: none;
		}
	}
</style>
