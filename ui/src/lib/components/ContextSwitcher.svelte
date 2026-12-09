<script lang="ts">
	import { untrack } from 'svelte';
	import { app } from '../state.svelte';
	import { session } from '../session.svelte';
	import { t } from '../i18n';
	import Icon from './Icon.svelte';
	import ProductionBadge from './ProductionBadge.svelte';
	import { relative } from '../format';
	import { switcherOrder } from '../places';
	import { CHECK_AT_MOST, reach, STALE_MS } from '../reach.svelte';
	import { touchScreen } from '../touch';

	const id = $props.id();
	let query = $state('');
	let input = $state<HTMLInputElement>();
	let list = $state<HTMLUListElement>();
	let active = $state(0);

	const filtered = $derived(
		switcherOrder(
			app.contexts.filter((c) =>
				[c.name, app.prefs.contextName(c.name), app.prefs.contextSettingsOf(c.name).label].some((text) =>
					text.toLowerCase().includes(query.toLowerCase())
				)
			),
			app.previousContext,
			app.cluster?.context ?? null,
			query
		)
	);
	/** The context ↑ and ↓ move to, and Enter picks, within the list as it is now. */
	const cursor = $derived(Math.min(active, filtered.length - 1));

	function toggle() {
		app.contextMenuOpen = !app.contextMenuOpen;
	}

	// However it opens: this button, Ctrl+Shift+C, or the context in the Overview's breadcrumb.
	$effect(() => {
		if (!app.contextMenuOpen) return;
		untrack(() => {
			query = '';
			active = 0;
			if (!touchScreen()) queueMicrotask(() => input?.focus());
			// Picks up contexts added to the kubeconfig since Kubri started.
			void app.reloadContexts(true);
			// So that a context that is down says so before anyone waits for it; not those checked only when asked.
			const others = app.contexts
				.map((c) => c.name)
				.filter((name) => name !== app.cluster?.context && !app.prefs.contextSettingsOf(name).manualCheck);
			if (others.length <= CHECK_AT_MOST) void reach.refresh(others, STALE_MS);
		});
	});

	function choose(name: string) {
		app.contextMenuOpen = false;
		if (name !== app.cluster?.context) void app.switchContext(name);
	}

	// Typing starts again at the first match.
	$effect(() => {
		void query;
		active = 0;
	});

	const optionId = (i: number) => `${id}-option-${i}`;

	function move(by: number) {
		if (!filtered.length) return;
		active = Math.max(0, Math.min(filtered.length - 1, cursor + by));
		list?.querySelector(`#${CSS.escape(optionId(active))}`)?.scrollIntoView({ block: 'nearest' });
	}

	function onkeydown(e: KeyboardEvent) {
		switch (e.key) {
			case 'ArrowDown':
				move(1);
				break;
			case 'ArrowUp':
				move(-1);
				break;
			case 'PageDown':
				move(8);
				break;
			case 'PageUp':
				move(-8);
				break;
			case 'Enter':
				if (filtered[cursor]) choose(filtered[cursor].name);
				break;
			default:
				return;
		}
		e.preventDefault();
	}

	function onwindowkeydown(e: KeyboardEvent) {
		// Here, not on the search field: on touch screens the field does not take focus when it opens.
		if (e.key === 'Escape' && app.contextMenuOpen) app.contextMenuOpen = false;
		// Ctrl/Cmd+Shift+C opens the switcher from anywhere.
		if ((e.ctrlKey || e.metaKey) && e.shiftKey && e.key.toLowerCase() === 'c') {
			e.preventDefault();
			toggle();
		}
	}
</script>

<svelte:window onkeydown={onwindowkeydown} />

<div class="switcher">
	<button
		class="current"
		onclick={toggle}
		title={app.cluster && !app.connecting
			? `${app.cluster.server} · ${app.cluster.version}\n${t('Switch context')} (Ctrl+Shift+C)`
			: `${t('Switch context')} (Ctrl+Shift+C)`}
		aria-haspopup="listbox"
		aria-expanded={app.contextMenuOpen}
	>
		<span
			class="dot"
			class:connecting={app.connecting}
			class:online={app.cluster && !app.connecting}
			style:--dot={app.cluster && !app.connecting ? app.contextSettings.color || null : null}
		></span>
		<span class="label">
			<span class="meta">{app.connecting ? (app.contexts.some((c) => c.name === app.connecting) ? t('Connecting…') : t('Opening…')) : app.snapshot ? t('Snapshot') : t('Context')}</span>
			<span class="name">
				{app.connecting ? app.prefs.contextName(app.connecting) : app.cluster ? app.prefs.contextName(app.cluster.context) : t('No context')}
			</span>
		</span>
		{#if app.cluster && app.production && !app.connecting}<ProductionBadge what="context" />{/if}
		<span class="chevron"><Icon name="chevron" size={16} /></span>
	</button>

	{#if app.contextMenuOpen}
		<div class="backdrop" onclick={() => (app.contextMenuOpen = false)} role="presentation"></div>
		<div class="menu">
			<div class="search">
				<input
					bind:this={input}
					bind:value={query}
					{onkeydown}
					role="combobox"
					aria-expanded="true"
					aria-controls="{id}-list"
					aria-autocomplete="list"
					aria-activedescendant={filtered.length ? optionId(cursor) : undefined}
					aria-label={t('Search contexts')}
					placeholder={t('Search contexts…')}
					spellcheck="false"
					autocomplete="off"
				/>
				<button class="reload" onclick={() => app.reloadContexts()} title={t('Reload kubeconfig')} aria-label={t('Reload kubeconfig')}>↻</button>
			</div>
			<ul id="{id}-list" role="listbox" aria-label={t('Contexts')} bind:this={list}>
				{#each filtered as ctx, i (ctx.name)}
					{@const settings = app.prefs.contextSettingsOf(ctx.name)}
					{@const known = reach.of[ctx.name]}
					<li role="presentation">
						<!-- The search field keeps the focus and points at the option ↑ and ↓ move to. -->
						<!-- Not mouseenter: a list that opens under a resting pointer keeps its first entry. -->
						<button
							id={optionId(i)}
							class:active={ctx.name === app.cluster?.context}
							class:cursor={i === cursor}
							onclick={() => choose(ctx.name)}
							onmousemove={() => (active = i)}
							role="option"
							tabindex="-1"
							aria-selected={ctx.name === app.cluster?.context}
						>
							<span class="name">
								{#if settings.color}<span class="swatch" style:background={settings.color}></span>{/if}
								{app.prefs.contextName(ctx.name)}
								{#if settings.production}<span class="badge production">{t('production')}</span>
								{:else if settings.label}<span class="badge">{settings.label}</span>{/if}
								{#if ctx.name === app.previousContext && ctx.name !== app.cluster?.context}<span class="badge">{t('previous')}</span>{/if}
								{#if app.warm.includes(ctx.name)}<span class="warm" title={t('Still connected: switching back is instant')}></span>{/if}
							</span>
							<span class="meta">
								{settings.displayName ? `${ctx.name} · ` : ''}{ctx.cluster ?? ''}{ctx.namespace ? ` · ns ${ctx.namespace}` : ''}
								{#if ctx.isDefault}<span class="badge">{t('default')}</span>{/if}
							</span>
							{#if known && !known.reachable && ctx.name !== app.cluster?.context}
								<span class="reach" title={known.error ?? ''}>
									<span class="state bad"></span>{known.summary}, {relative(new Date(known.at).toISOString(), Date.now())}
								</span>
							{/if}
						</button>
					</li>
				{:else}
					<li class="empty" role="presentation">{t('No matching contexts')}</li>
				{/each}
			</ul>
			<!-- Snapshots and kubeconfig files are files on the computer, out of reach of a remote device. -->
			{#if !session.remote}
				<div class="footer">
					<button
						onclick={() => {
							app.contextMenuOpen = false;
							app.showSnapshot();
						}}
					>
						<Icon name="camera" size={15} /> {t('Snapshots…')}
					</button>
					<button
						onclick={() => {
							app.contextMenuOpen = false;
							app.kubeconfigFilesOpen = true;
						}}
					>
						<Icon name="config" size={15} /> {t('Kubeconfig files…')}
					</button>
				</div>
			{/if}
		</div>
	{/if}
</div>

<style>
	.reach {
		display: flex;
		align-items: center;
		gap: 6px;
		margin-top: 2px;
		color: var(--bad);
		font-size: 12px;
	}
	.state {
		width: 7px;
		height: 7px;
		border-radius: 50%;
		flex: none;
	}
	.state.bad {
		background: var(--bad);
	}
	.warm {
		width: 7px;
		height: 7px;
		margin-left: 2px;
		border-radius: 50%;
		background: var(--ok, #2da44e);
		flex: none;
	}
	.footer {
		padding: 6px;
		border-top: 1px solid var(--border);
	}
	.footer button {
		display: flex;
		align-items: center;
		gap: 8px;
		width: 100%;
		padding: 6px 8px;
		border: none;
		border-radius: 6px;
		background: none;
		color: var(--text-muted);
		font-size: 12.5px;
		text-align: left;
	}
	.footer button:hover {
		background: var(--surface-2);
		color: var(--text);
	}
	.switcher {
		position: relative;
	}
	.current {
		display: flex;
		align-items: center;
		gap: 10px;
		min-width: 150px;
		max-width: 260px;
		padding: 5px 8px;
		border: 1px solid transparent;
		border-radius: 8px;
		background: none;
		text-align: left;
	}
	.current:hover {
		background: var(--surface-2);
	}
	.current .meta {
		font-size: 10.5px;
	}
	.label {
		display: flex;
		flex-direction: column;
		min-width: 0;
		flex: 1;
	}
	.name {
		font-weight: 600;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.meta {
		font-size: 12px;
		color: var(--text-muted);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.chevron {
		display: flex;
		color: var(--text-muted);
	}
	.dot {
		width: 8px;
		height: 8px;
		border-radius: 50%;
		background: var(--text-muted);
		flex: none;
	}
	.dot.online {
		background: var(--dot, var(--ok));
		box-shadow: 0 0 0 3px color-mix(in srgb, var(--dot, var(--ok)) 25%, transparent);
	}
	.dot.connecting {
		background: var(--warn);
		animation: pulse 1s infinite alternate;
	}
	@keyframes pulse {
		to {
			opacity: 0.3;
		}
	}
	.backdrop {
		position: fixed;
		inset: 0;
		z-index: 10;
	}
	.menu {
		position: absolute;
		top: calc(100% + 6px);
		left: 0;
		z-index: 11;
		width: min(420px, calc(100vw - 32px));
		max-height: 60vh;
		display: flex;
		flex-direction: column;
		background: var(--surface-1);
		border: 1px solid var(--border);
		border-radius: 10px;
		box-shadow: var(--shadow);
		overflow: hidden;
	}
	.search {
		display: flex;
		gap: 6px;
		padding: 8px;
		border-bottom: 1px solid var(--border);
	}
	.search input {
		flex: 1;
	}
	.reload {
		width: 32px;
		border-radius: 6px;
		background: var(--surface-2);
		border: 1px solid var(--border);
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 4px;
		overflow-y: auto;
	}
	li button {
		display: flex;
		flex-direction: column;
		width: 100%;
		padding: 8px 10px;
		border-radius: 6px;
		text-align: left;
		background: none;
		border: none;
	}
	li button.cursor {
		background: var(--surface-2);
	}
	li button.active {
		background: color-mix(in srgb, var(--accent) 15%, transparent);
	}
	li button.active.cursor {
		box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--accent) 55%, transparent);
	}
	.badge {
		margin-left: 6px;
		padding: 0 6px;
		border-radius: 4px;
		font-size: 11px;
		background: var(--surface-2);
		color: var(--text);
	}
	.badge.production {
		background: color-mix(in srgb, var(--bad) 16%, var(--surface-1));
		color: var(--bad);
	}
	.swatch {
		display: inline-block;
		width: 9px;
		height: 9px;
		margin-right: 4px;
		border-radius: 50%;
		vertical-align: 1px;
	}
	.empty {
		padding: 12px;
		color: var(--text-muted);
	}
	/* In a phone's header the button starts right of the menu button: the list spans the screen. */
	@media (max-width: 720px) {
		.menu {
			position: fixed;
			top: calc(env(safe-area-inset-top) + 52px);
			right: calc(env(safe-area-inset-right) + 8px);
			left: calc(env(safe-area-inset-left) + 8px);
			width: auto;
		}
	}
	/* Rows a finger can pick, below a header made taller for it. */
	@media (hover: none) and (pointer: coarse) {
		.current {
			min-height: 44px;
		}
		li button {
			padding: 12px;
			font-size: 15px;
		}
		li button .meta {
			font-size: 13px;
		}
		.reload {
			width: 44px;
		}
	}
	@media (max-width: 720px) and (hover: none) and (pointer: coarse) {
		.menu {
			top: calc(env(safe-area-inset-top) + 60px);
		}
		/* Beside the header's bigger buttons, every pixel goes to the context's name. */
		.current {
			gap: 6px;
			padding-inline: 6px;
		}
	}
</style>
