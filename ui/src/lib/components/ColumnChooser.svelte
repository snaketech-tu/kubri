<script lang="ts">
	import { t } from '../i18n';
	import type { ColumnSettings } from '../api';
	import { NO_COLUMNS, moved, toggled, type Arrangeable } from '../columns';
	import { app } from '../state.svelte';
	import Icon from './Icon.svelte';
	import Phrase from './Phrase.svelte';

	let {
		kind,
		columns,
		settings,
		defaults = NO_COLUMNS,
		wide,
		onchange,
		onclose
	}: {
		kind: string;
		/** Every column the list can show, in the order it shows them. */
		columns: (Arrangeable & { custom?: boolean })[];
		settings: ColumnSettings;
		/** What resetting goes back to. */
		defaults?: ColumnSettings;
		wide: boolean;
		onchange: (settings: ColumnSettings) => void;
		onclose: () => void;
	} = $props();

	let name = $state('');
	let path = $state('');
	let box = $state<HTMLDivElement>();
	/** Where it shows as a popover, over everything else: below the element it is in, at its right edge. */
	let place = $state<{ top: number; right: number; maxHeight: number } | null>(null);

	const canPopover = typeof HTMLElement !== 'undefined' && 'showPopover' in HTMLElement.prototype;

	function position() {
		const anchor = box?.parentElement?.getBoundingClientRect();
		if (!anchor) return;
		const top = anchor.bottom + 6;
		place = {
			top,
			right: Math.max(8, window.innerWidth - anchor.right),
			maxHeight: Math.max(160, Math.min(window.innerHeight * 0.7, window.innerHeight - top - 8))
		};
	}

	/** What had the focus when it opened, such as its button, for Esc to go back to. */
	const opener = typeof document === 'undefined' ? null : (document.activeElement as HTMLElement | null);

	$effect(() => {
		if (!box || !canPopover) return;
		box.showPopover();
		position();
		const scrolled = (e: Event) => {
			if (!box?.contains(e.target as Node)) position();
		};
		document.addEventListener('scroll', scrolled, true);
		window.addEventListener('resize', position);
		return () => {
			document.removeEventListener('scroll', scrolled, true);
			window.removeEventListener('resize', position);
		};
	});

	const labels = $derived(columns.map((c) => c.label));
	/** Shown without the wide view; a column only the wide view shows says so. */
	const checked = (c: Arrangeable) =>
		!settings.hidden.includes(c.label) && (!c.wideOnly || settings.shown.includes(c.label));

	function add(e: SubmitEvent) {
		e.preventDefault();
		const p = path.trim();
		if (!p) return;
		const label = name.trim() || p;
		onchange({
			...settings,
			custom: [...settings.custom.filter((c) => c.path !== p), { name: label, path: p }]
		});
		name = '';
		path = '';
	}

	function remove(label: string) {
		onchange({
			...settings,
			custom: settings.custom.filter((c) => c.name !== label),
			hidden: settings.hidden.filter((l) => l !== label),
			order: settings.order.filter((l) => l !== label)
		});
	}

	// Another overlay, such as the context switcher, takes over: the chooser would stay on top of it.
	$effect(() => {
		if (app.overlayOpen) onclose();
	});

	/**
	 * Esc closes it wherever the focus is, as on its button right after a click, before the list
	 * takes Esc to close the inspector.
	 */
	function onkeydown(e: KeyboardEvent) {
		if (e.key !== 'Escape' || app.overlayOpen) return;
		e.preventDefault();
		e.stopPropagation();
		if (opener?.isConnected && box?.contains(document.activeElement)) opener.focus();
		onclose();
	}

	function onpointerdown(e: PointerEvent) {
		const t = e.target as Node;
		if (box && !box.contains(t) && !(t as HTMLElement).closest?.('.chooser')) onclose();
	}
</script>

<svelte:window {onpointerdown} onkeydowncapture={onkeydown} />

<div
	class="popover"
	role="dialog"
	aria-label={t('Columns for {kind}', { kind })}
	tabindex="-1"
	popover={canPopover ? 'manual' : undefined}
	style:top={place ? `${place.top}px` : null}
	style:right={place ? `${place.right}px` : null}
	style:max-height={place ? `${place.maxHeight}px` : null}
	bind:this={box}
>
	<div class="head">
		<strong>{t('Columns for {kind}', { kind })}</strong>
		<button class="link" onclick={() => onchange(defaults)} disabled={JSON.stringify(settings) === JSON.stringify(defaults)}>
			{t('Reset')}
		</button>
	</div>
	<ul>
		{#each columns as c, i (c.label)}
			<li>
				<label>
					<input type="checkbox" checked={checked(c)} onchange={(e) => onchange(toggled(settings, c, e.currentTarget.checked))} />
					<span>{c.label}</span>
					{#if c.custom}<span class="tag">{t('JSONPath')}</span>{/if}
					{#if c.wideOnly && !checked(c)}<span class="tag" title={wide ? t('Shows in the wide view, which is on') : t('Shows in the wide view')}>{t('wide')}</span>{/if}
				</label>
				<span class="moves">
					<button onclick={() => onchange(moved(settings, labels, c.label, -1))} disabled={i === 0} aria-label={t('Move {label} up', { label: c.label })} title={t('Move up')}>
						<Icon name="up" size={13} />
					</button>
					<button
						onclick={() => onchange(moved(settings, labels, c.label, 1))}
						disabled={i === columns.length - 1}
						aria-label={t('Move {label} down', { label: c.label })}
						title={t('Move down')}
					>
						<Icon name="chevron" size={13} />
					</button>
					{#if c.custom}
						<button onclick={() => remove(c.label)} aria-label={t('Remove {label}', { label: c.label })} title={t('Remove')}><Icon name="close" size={13} /></button>
					{/if}
				</span>
			</li>
		{/each}
	</ul>
	<form onsubmit={add}>
		<strong>{t('Add a column')}</strong>
		<input bind:value={name} placeholder={t('Name, such as Node')} aria-label={t('Column name')} spellcheck="false" />
		<input bind:value={path} placeholder={t('JSONPath, such as .spec.nodeName')} aria-label={t('JSONPath')} spellcheck="false" required />
		<button type="submit" disabled={!path.trim()}>{t('Add')}</button>
		<p class="hint">
			<Phrase
				text={t('Like {command}: {first}, {second}.')}
				code={{ command: 'kubectl get -o custom-columns', first: '.spec.containers[*].image', second: '.metadata.labels.app' }}
			/>
		</p>
	</form>
</div>

<style>
	.popover {
		position: absolute;
		top: calc(100% + 6px);
		right: 0;
		z-index: 30;
		display: flex;
		flex-direction: column;
		gap: 8px;
		width: 320px;
		max-width: calc(100vw - 16px);
		max-height: 70vh;
		padding: 12px;
		border: 1px solid var(--border);
		border-radius: 10px;
		background: var(--surface-1);
		box-shadow: var(--shadow);
		overflow: auto;
		color: var(--text);
		font-size: 12.5px;
	}
	/* Over everything else, placed below its button from the script. */
	.popover:popover-open {
		position: fixed;
		bottom: auto;
		left: auto;
		margin: 0;
	}
	.head {
		display: flex;
		justify-content: space-between;
		align-items: center;
	}
	ul {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 8px;
		padding: 2px 0;
	}
	label {
		display: flex;
		align-items: center;
		gap: 6px;
		min-width: 0;
	}
	label span:not(.tag) {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.tag {
		padding: 0 5px;
		border-radius: 4px;
		background: var(--surface-2);
		color: var(--text-muted);
		font-size: 10.5px;
	}
	.moves {
		display: flex;
		gap: 2px;
		flex: none;
	}
	.moves button {
		display: grid;
		place-items: center;
		width: 24px;
		height: 22px;
		padding: 0;
		border: 1px solid var(--border-subtle);
		border-radius: 5px;
		background: none;
		color: var(--text-muted);
	}
	.moves button:disabled {
		opacity: 0.35;
	}
	form {
		display: grid;
		gap: 6px;
		padding-top: 8px;
		border-top: 1px solid var(--border-subtle);
	}
	form input {
		padding: 5px 8px;
		border: 1px solid var(--border);
		border-radius: 6px;
		background: var(--surface-1);
		color: var(--text);
		font-family: var(--mono);
		font-size: 12px;
	}
	form button {
		justify-self: start;
		padding: 4px 12px;
		border: 1px solid var(--border);
		border-radius: 6px;
		background: var(--surface-1);
	}
	.hint {
		margin: 0;
		color: var(--text-muted);
	}
	.hint :global(code) {
		font-family: var(--mono);
		font-size: 11.5px;
	}
	.link {
		padding: 0;
		border: none;
		background: none;
		color: var(--accent-strong);
		font-size: 12px;
	}
	.link:disabled {
		color: var(--text-muted);
	}
</style>
