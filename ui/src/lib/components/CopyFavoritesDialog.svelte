<script lang="ts">
	import { untrack } from 'svelte';
	import { lightDismiss } from '../dismiss';
	import type { FavoriteCopy } from '../api';
	import { plural, t } from '../i18n';
	import { app, favoriteLabel, type Dialog } from '../state.svelte';
	import Phrase from './Phrase.svelte';
	import Select from './Select.svelte';

	let { dialog }: { dialog: Extract<Dialog, { kind: 'copyFavorites' }> } = $props();

	let box = $state<HTMLDialogElement>();
	const from = untrack(() => app.cluster?.context ?? '');
	const others = $derived(app.contexts.filter((c) => c.name !== from).map((c) => ({ value: c.name, label: app.prefs.contextName(c.name) })));
	let to = $state(untrack(() => others[0]?.value ?? ''));
	let busy = $state(false);
	let copy = $state<FavoriteCopy | null>(null);
	const starting = untrack(() => dialog.favorites.some((f) => f.startOnConnect));
	const production = $derived(!!to && app.prefs.contextSettingsOf(to).production);
	const lead = untrack(() => leadText(dialog.favorites.length, dialog.label));

	function leadText(n: number, label: string | null): string {
		return label === null
			? plural(n, 'Copies {n} favorite with the same local port, name and stack. Favorites the other context has already stay as they are.', 'Copies {n} favorites with the same local ports, names and stacks. Favorites the other context has already stay as they are.')
			: plural(n, 'Copies {n} favorite of {label} with the same local port, name and stack. Favorites the other context has already stay as they are.', 'Copies {n} favorites of {label} with the same local ports, names and stacks. Favorites the other context has already stay as they are.');
	}

	$effect(() => {
		const previous = document.activeElement as HTMLElement | null;
		box?.showModal();
		return () => previous?.focus();
	});

	function close() {
		if (!busy) app.dialog = null;
	}

	async function run() {
		if (!to || busy) return;
		busy = true;
		copy = await app.favorites.copyTo(to, dialog.favorites);
		busy = false;
	}
</script>

<dialog
	{@attach lightDismiss}
	class="dialog"
	aria-label={t('Copy favorites to another context')}
	aria-busy={busy}
	bind:this={box}
	oncancel={(e) => {
		e.preventDefault();
		close();
	}}
>
	<h2>{t('Copy favorites to another context')}</h2>
	{#if !copy}
		<p class="lead">
			<Phrase text={lead} strong={{ label: dialog.label ?? '' }} />
		</p>
		{#if others.length}
			<label class="field">
				{t('To context')}
				<Select bind:value={to} options={others} searchable aria-label={t('To context')} />
			</label>
		{:else}
			<p class="note">{t('There is no other context to copy to.')}</p>
		{/if}
		{#if starting && to}
			<p class="note">
				<Phrase
					text={production
						? t('{context} is a production context, so the copies do not start on connect there.')
						: t('Favorites that start on connect start on connect in {context} too.')}
					strong={{ context: app.prefs.contextName(to) }}
				/>
			</p>
		{/if}
		<div class="buttons">
			<button type="button" class="secondary" onclick={close}>{t('Cancel')}</button>
			<button type="button" class="primary" onclick={run} disabled={busy || !to}>{busy ? t('Copying…') : t('Copy')}</button>
		</div>
	{:else}
		<p class="lead" role="status">
			<Phrase
				text={plural(copy.added, 'Added {n} favorite to {context}.', 'Added {n} favorites to {context}.')}
				strong={{ context: app.prefs.contextName(to) }}
			/>
		</p>
		{#if copy.skipped.length}
			<h3>{t('Left as they are, as it has them already')}</h3>
			<ul>
				{#each copy.skipped as f, i (i)}<li>{favoriteLabel(f)}</li>{/each}
			</ul>
		{/if}
		{#if copy.conflicts.length}
			<h3 class="warn">{t('Not copied, as another favorite there uses the local port')}</h3>
			<ul>
				{#each copy.conflicts as c, i (i)}
					<li>{t('{name}: port {port} is used by {other}', { name: favoriteLabel(c.favorite), port: c.favorite.localPort, other: favoriteLabel(c.by) })}</li>
				{/each}
			</ul>
		{/if}
		<div class="buttons">
			<button type="button" class="primary" onclick={close}>{t('Done')}</button>
		</div>
	{/if}
</dialog>

<style>
	.dialog {
		position: fixed;
		inset: 0;
		z-index: 51;
		width: min(520px, calc(100vw - 32px));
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
		margin: 0 0 6px;
		font-size: 17px;
	}
	h3 {
		margin: 14px 0 6px;
		font-size: 13px;
	}
	.lead {
		margin: 0 0 14px;
		color: var(--text-muted);
		font-size: 13px;
	}
	.lead :global(strong) {
		color: var(--text);
	}
	.field {
		display: grid;
		gap: 5px;
		font-size: 12px;
		color: var(--text-muted);
	}
	ul {
		margin: 0;
		padding-left: 18px;
		font-size: 13px;
	}
	li {
		overflow-wrap: anywhere;
	}
	.note,
	.warn {
		color: var(--warn);
	}
	.note {
		font-size: 13px;
	}
	.buttons {
		display: flex;
		justify-content: flex-end;
		gap: 8px;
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
	.primary:disabled {
		opacity: 0.6;
	}
	.secondary {
		border: 1px solid var(--border);
		background: var(--surface-1);
	}
</style>
