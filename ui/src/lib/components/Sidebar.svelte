<script lang="ts">
	import type { FavoriteForward, ResourceInfo } from '../api';
	import type { FavoriteGroup } from '../favorite-groups';
	import logo from '../assets/logo.svg';
	import { version } from '../../../package.json';
	import { NAV_SECTIONS, SIDEBAR_TOOLS, pluralKind, toolOf, toolsFor } from '../nav';
	import { samePin } from '../pins';
	import { clampWidth, followDrag } from '../resize';
	import { t } from '../i18n';
	import { roving } from '../roving';
	import { stored, storedList, store } from '../storage';
	import { session } from '../session.svelte';
	import { app, byStack, favoriteKey, favoriteMatches, favoriteRoute, sameResource } from '../state.svelte';
	import Icon, { type IconName } from './Icon.svelte';

	// Resources are sorted with the core group first, so core events win over events.k8s.io.
	const sections = $derived(
		NAV_SECTIONS.map(({ title, items }) => ({
			title,
			items: items.flatMap(({ plural, label, icon }) => {
				const resource = app.resources.find((r) => r.plural === plural && r.verbs.includes('watch'));
				return resource ? [{ resource, label, icon }] : [];
			})
		})).filter((s) => s.items.length)
	);

	/** The objects opened lately in this context, without the ones already pinned. */
	const recents = $derived(
		app.pins.recent
			.filter((r) => r.context === app.cluster?.context && r.name && !app.pins.here.some((p) => samePin(p, r)))
			.slice(0, 3)
	);

	/** With many favorites, a filter narrows them to a plain list of those that match. */
	let favoriteFilter = $state('');
	const filtering = $derived(app.favorites.here.length > 10 && !!favoriteFilter.trim());
	const matching = $derived(filtering ? app.favorites.here.filter((f) => favoriteMatches(f, favoriteFilter)) : app.favorites.here);
	/** The sidebar lists favorites by stack, the others by namespace, each folded until opened and saying how many run. */
	const favoriteGroups = $derived(filtering ? null : byStack(app.favorites.here));
	const GROUPS_KEY = 'kubri.favoriteGroups';
	/** The groups opened, by context and stack or namespace, kept in the browser. */
	let openGroups = $state<string[]>(storedList<string>(GROUPS_KEY));
	// Namespaces keep the keys of the time before stacks, so groups opened then stay open.
	const groupKey = (group: FavoriteGroup) => `${app.cluster?.context ?? ''}/${group.stack === null ? group.namespace : group.key}`;
	function toggleGroup(group: FavoriteGroup) {
		const key = groupKey(group);
		openGroups = openGroups.includes(key) ? openGroups.filter((k) => k !== key) : [...openGroups, key];
		store(GROUPS_KEY, JSON.stringify(openGroups));
	}

	const FOLDED_KEY = 'kubri.favoritesFolded';
	/** The whole list of favorites folded away under Port-forwards; kept in the browser. */
	let favoritesFolded = $state(stored(FOLDED_KEY) === 'on');
	function toggleFavorites() {
		favoritesFolded = !favoritesFolded;
		store(FOLDED_KEY, favoritesFolded ? 'on' : 'off');
	}
	/** How many of the connected context's favorites run. */
	const favoritesOn = $derived(app.favorites.here.filter((f) => !!app.favorites.running(f)).length);

	const running = $derived(app.benchmarks.filter((b) => b.state === 'running').length);

	const KEYS_TIP_KEY = 'kubri.keysTip';
	/** The reminder of the keys, until it is hidden; kept in the browser. */
	let keysTip = $state(stored(KEYS_TIP_KEY) !== 'off');
	function hideKeysTip() {
		keysTip = false;
		store(KEYS_TIP_KEY, 'off');
	}

	const listedTools = $derived(toolsFor(session.remote).slice(0, SIDEBAR_TOOLS));
	const tool = $derived(toolOf(app.page));
	/** On a tool the sidebar does not list, All tools shows where you are. */
	const otherTool = $derived(app.page === 'tools' || (tool !== null && !listedTools.some((entry) => entry.id === tool)));

	/** A search of its own, unless it is one saved in the sidebar. */
	const searching = $derived(app.page === 'search' && !app.prefs.settings.searches.some((s) => s.query === app.searchQuery));

	/** Marks the entry of the page shown, for screen readers as for the eye. */
	const here = (on: boolean) => (on ? ('page' as const) : undefined);

	const isOpen = (r: ResourceInfo) => app.page === 'resources' && !!app.selected && sameResource(r, app.selected);
	/** A list the sidebar does not name lights up All kinds, where it was found. */
	const otherKind = $derived(
		app.page === 'kinds' || (app.page === 'resources' && !!app.selected && !sections.some((s) => s.items.some((i) => isOpen(i.resource))))
	);

	// A shade at the bottom says there is more below, until the list is scrolled to its end.
	let scroller = $state<HTMLDivElement>();
	let items = $state<HTMLDivElement>();
	let more = $state(false);
	function measure() {
		if (scroller) more = scroller.scrollTop + scroller.clientHeight < scroller.scrollHeight - 4;
	}
	$effect(() => {
		if (!scroller || !items) return;
		const observer = new ResizeObserver(measure);
		observer.observe(scroller);
		observer.observe(items);
		return () => observer.disconnect();
	});

	/** The sidebar is at least as wide as by default, and leaves the page most of the window. */
	const MIN_WIDTH = 220;
	const MAX_WIDTH = 480;
	let nav = $state<HTMLElement>();
	let width = $state(0);

	function resize(width: number) {
		app.layout.sidebarWidth = clampWidth(width, MIN_WIDTH, MAX_WIDTH);
	}

	/** Drags the right edge of the sidebar. */
	function onpointerdown(e: PointerEvent) {
		if (!nav) return;
		const left = nav.getBoundingClientRect().left;
		followDrag(e, (x) => resize(x - left));
	}

	function onresizekey(e: KeyboardEvent) {
		const step = e.shiftKey ? 80 : 20;
		if (e.key === 'ArrowRight') resize(width + step);
		else if (e.key === 'ArrowLeft') resize(width - step);
		else if (e.key === 'Home') app.layout.sidebarWidth = null;
		else return;
		e.preventDefault();
		e.stopPropagation();
	}
</script>

<nav aria-label={t('Cluster navigation')} bind:this={nav} bind:offsetWidth={width}>
	<div class="brand">
		<img src={logo} alt="" width="28" height="28" />
		<span>kubri</span>
		<span class="version" aria-label={t('Version {version}', { version })}>v{version}</span>
	</div>
	<div class="list">
		<div class="scroll" bind:this={scroller} onscroll={measure}>
			<div class="items" bind:this={items} {@attach roving({ items: 'button:not(.side)', orientation: 'vertical' })}>
				{#if app.pins.here.length}
					<h3 class="first">{t('Pinned')}</h3>
					{#each app.pins.here as pin (`${pin.group}/${pin.plural}/${pin.namespace ?? ''}/${pin.name}`)}
						<div class="pin">
							<button onclick={() => app.pins.open(pin)} title={pin.name ? `${pin.kind} ${pin.namespace ? `${pin.namespace}/` : ''}${pin.name}` : t('{kind} list', { kind: pin.kind })}>
								<Icon name="bookmark" size={16} />
								<span class="label">{pin.name || pluralKind(pin.kind, pin.plural)}</span>
							</button>
							<button class="unpin side" onclick={() => app.pins.toggle(pin)} title={t('Unpin')} aria-label={t('Unpin {name}', { name: pin.name || pin.kind })}>×</button>
						</div>
					{/each}
					<hr />
				{/if}
				<button class:active={app.page === 'pulses'} aria-current={here(app.page === 'pulses')} onclick={() => app.showPulses()} title="{t('Health, warnings and use of this cluster')} (:pulses)">
					<Icon name="overview" />
					<span class="label">{t('Overview')}</span>
					<span class="hint">:pulses</span>
				</button>
				<button class:active={app.page === 'fleet'} aria-current={here(app.page === 'fleet')} onclick={() => app.showFleet()} title="{t('Every context at once')} (:fleet)">
					<Icon name="fleet" />
					<span class="label">{t('Clusters')}</span>
					<span class="hint">:fleet</span>
				</button>
				<button
					class:active={searching}
					aria-current={here(searching)}
					onclick={() => app.showSearch()}
					title="{t('Objects by name, label and field')} (:search)"
				>
					<Icon name="search" />
					<span class="label">{t('Search the cluster')}</span>
					<span class="hint">:search</span>
				</button>
				{#each app.prefs.settings.searches as saved (saved.name)}
					<button
						class="saved"
						class:active={app.page === 'search' && app.searchQuery === saved.query}
						aria-current={here(app.page === 'search' && app.searchQuery === saved.query)}
						onclick={() => app.showSearch(saved.query)}
						title={saved.query}
					>
						<Icon name="bookmark" size={16} />
						<span class="label">{saved.name}</span>
					</button>
				{/each}
				<button class:active={app.page === 'create'} aria-current={here(app.page === 'create')} onclick={() => app.showCreate()} title="{t('Create from a template or YAML')} (:new)">
					<Icon name="plus" />
					<span class="label">{t('Create')}</span>
					<span class="hint">:new</span>
				</button>

				<h3>{t('Tools')}</h3>
				{#each listedTools as entry (entry.id)}
					<button class:active={tool === entry.id} aria-current={here(tool === entry.id)} onclick={() => app.showTool(entry.id)} title="{entry.detail} ({entry.command})">
						<Icon name={entry.icon} />
						<span class="label">{entry.label}</span>
						{#if entry.id === 'portforwards' && app.forwards.length}
							<span class="badge" title={t('Running')}>{app.forwards.length}</span>
						{:else}
							<span class="hint">{entry.command}</span>
						{/if}
					</button>
					{#if entry.id === 'portforwards' && app.favorites.here.length}
						<button
							class="favorite-group favorites-fold"
							aria-expanded={!favoritesFolded}
							onclick={toggleFavorites}
							title={t('{on} of {n} favorites running', { on: favoritesOn, n: app.favorites.here.length })}
						>
							<span class="chevron" class:opened={!favoritesFolded} aria-hidden="true"><Icon name="chevron" size={14} /></span>
							<span class="label">{t('Favorites')}</span>
							<span class="hint count">{favoritesOn}/{app.favorites.here.length}</span>
						</button>
					{/if}
					{#if entry.id === 'portforwards' && !favoritesFolded}
						{#if app.favorites.here.length > 10}
							<input
								class="favorite-filter"
								bind:value={favoriteFilter}
								placeholder={t('Filter favorites…')}
								aria-label={t('Filter favorites')}
								spellcheck="false"
								onkeydown={(e) => {
									if (e.key === 'Escape') {
										// Clearing the filter is all Esc does then; the drawer stays open.
										if (favoriteFilter) {
											e.preventDefault();
											e.stopPropagation();
										}
										favoriteFilter = '';
										e.currentTarget.blur();
									}
								}}
							/>
						{/if}
						{#if favoriteGroups}
							{#each favoriteGroups as group (group.key)}
								{@const opened = openGroups.includes(groupKey(group))}
								{@const on = group.favorites.filter((f) => !!app.favorites.running(f)).length}
								{@const name = group.stack ?? group.namespace}
								<div class="pin">
									<button
										class="favorite-group"
										aria-expanded={opened}
										onclick={() => toggleGroup(group)}
										title={t('{on} of {n} running in {namespace}', { on, n: group.favorites.length, namespace: name })}
									>
										<span class="chevron" class:opened aria-hidden="true"><Icon name="chevron" size={14} /></span>
										<span class="label" class:mono={group.stack === null}>{group.stack ?? (group.namespace || t('No namespace'))}</span>
										<span class="hint count">{on}/{group.favorites.length}</span>
									</button>
									<button
										class="side all"
										onclick={() => app.favorites.switchAll(group.favorites, on === 0)}
										title={on ? t('Stop all in {namespace}', { namespace: name }) : t('Start all in {namespace}', { namespace: name })}
										aria-label={on ? t('Stop all in {namespace}', { namespace: name }) : t('Start all in {namespace}', { namespace: name })}
									>{on ? '■' : '▶'}</button>
								</div>
								{#if opened}
									{#each group.favorites as favorite (favoriteKey(favorite))}
										{@render favoriteButton(favorite, true)}
									{/each}
								{/if}
							{/each}
						{:else}
							{#each matching as favorite (favoriteKey(favorite))}
								{@render favoriteButton(favorite)}
							{/each}
						{/if}
					{/if}
				{/each}
				<button class:active={otherTool} aria-current={here(otherTool)} onclick={() => app.showTools()} title="{t('Every tool, with what it does')} (:tools)">
					<Icon name="tools" />
					<span class="label">{t('All tools')}</span>
					{#if running}
						<span class="badge" title={t('Benchmarks running')}>{running}</span>
					{:else}
						<span class="hint">:tools</span>
					{/if}
				</button>

				{#each sections as section (section.title)}
					<h3>{section.title}</h3>
					{#each section.items as { resource, label, icon } (resource.plural)}
						{@render item(resource, label, icon)}
					{/each}
				{/each}
				<button class:active={otherKind} aria-current={here(otherKind)} onclick={() => app.showKinds()} title="{t('Every kind the cluster serves, with a search')} (:kinds)">
					<Icon name="kinds" />
					<span class="label">{t('All kinds')}</span>
					<span class="hint">:kinds</span>
				</button>

				{#if recents.length}
					<h3>{t('Recent')}</h3>
					{#each recents as recent (`${recent.group}/${recent.plural}/${recent.namespace ?? ''}/${recent.name}`)}
						<button onclick={() => app.pins.open(recent)} title="{recent.kind} {recent.namespace ? `${recent.namespace}/` : ''}{recent.name}">
							<Icon name="history" size={16} />
							<span class="label">{recent.name}</span>
							<span class="hint">{recent.kind}</span>
						</button>
					{/each}
				{/if}
			</div>
		</div>
		<div class="shade" class:on={more} aria-hidden="true"></div>
	</div>
	<div class="bottom">
		<button class:active={app.page === 'integrations'} aria-current={here(app.page === 'integrations')} onclick={() => app.showIntegrations()} title=":integrations">
			<Icon name="plug" />
			<span class="label">{t('Integrations')}</span>
		</button>
		<button class:active={app.page === 'config'} aria-current={here(app.page === 'config')} onclick={() => app.showConfig()} title=":config">
			<Icon name="settings" />
			<span class="label">{t('Settings')}</span>
		</button>
		{#if keysTip}
			<div class="keys">
				<strong><Icon name="terminal" size={16} /> {t('Your keys. Still here.')}</strong>
				<span>{t('Use')} <kbd>:</kbd> {t('or')} <kbd>Ctrl K</kbd> {t('to jump anywhere.')}</span>
				<button class="dismiss" onclick={hideKeysTip} title={t('Hide this tip')} aria-label={t('Hide this tip')}>
					<Icon name="close" size={14} />
				</button>
			</div>
		{/if}
		<button onclick={() => (app.activity.open = true)} title={t('Changes made in this session, with undo')}>
			<Icon name="history" />
			<span class="label">{t('Activity')}</span>
			{#if app.activity.entries.length}<span class="badge">{app.activity.entries.length}</span>{/if}
		</button>
		<button class="help" onclick={() => (app.helpOpen = true)} title="{t('Keys and commands')} (?)">
			<Icon name="book" />
			<span class="label">{t('Shortcuts & help')}</span>
		</button>
	</div>
	<!-- A focusable separator is a widget: it takes the arrow keys. -->
	<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
	<div
		class="resize"
		role="separator"
		aria-orientation="vertical"
		aria-label={t('Resize the sidebar')}
		aria-valuenow={width}
		aria-valuemin={MIN_WIDTH}
		aria-valuemax={MAX_WIDTH}
		tabindex="0"
		title={t('Drag to resize, double-click for the default width')}
		{onpointerdown}
		ondblclick={() => (app.layout.sidebarWidth = null)}
		onkeydown={onresizekey}
	></div>
</nav>

{#snippet favoriteButton(favorite: FavoriteForward, nested = false)}
	{@const on = !!app.favorites.running(favorite)}
	{@const busy = app.favorites.switching.includes(favorite)}
	<button
		class="favorite"
		class:nested
		class:on
		aria-pressed={on}
		aria-busy={busy}
		onclick={() => app.favorites.switch(favorite)}
		title="{favorite.name ? `${favorite.name} · ` : ''}{favoriteRoute(favorite)}{favorite.address ? ` · ${favorite.address}` : ''} · {on ? t('Click to stop') : t('Click to start')}"
	>
		<span class="dot" aria-hidden="true"></span>
		<span class="label">{favorite.name || favorite.target.name}</span>
		<span class="hint">{busy ? '…' : `:${favorite.localPort}`}</span>
	</button>
{/snippet}

{#snippet item(r: ResourceInfo, label: string, icon: IconName)}
	<button
		class:active={isOpen(r)}
		aria-current={isOpen(r) ? 'page' : undefined}
		onclick={() => app.open(r)}
		title={r.shortNames.length ? `:${r.shortNames[0]}` : `:${r.plural}`}
	>
		<Icon name={icon} />
		<span class="label">{label}</span>
	</button>
{/snippet}

<style>
	.favorite .hint {
		font-family: var(--mono);
	}
	.favorite-filter {
		width: calc(100% - 28px);
		margin: 2px 6px 4px 22px;
		padding: 4px 8px;
		border: 1px solid var(--border);
		border-radius: 6px;
		background: var(--surface-1);
		color: var(--text);
		font-size: 12.5px;
	}
	/* With only the icons, there is no room to type. */
	@media (min-width: 721px) and (max-width: 900px) {
		.favorite-filter {
			display: none;
		}
	}
	/* The local port tells favorites apart while the sidebar has room for it. */
	@media (min-width: 1101px) {
		.favorite .hint {
			display: inline;
		}
	}
	.favorite-group .chevron {
		display: inline-flex;
		margin: 0 3px;
		color: var(--text-muted);
		transform: rotate(-90deg);
		transition: transform 0.12s;
	}
	.favorite-group .chevron.opened {
		transform: none;
	}
	.favorite-group .label {
		font-size: 12.5px;
	}
	.favorite-group .count {
		display: inline;
		font-family: var(--mono);
	}
	.favorites-fold .label {
		color: var(--text-muted);
		font-weight: 600;
	}
	/* Each level sits one step (16px) further in, so the list reads as a tree: Favorites, then
	   the groups, then the favorites of each group. */
	.pin .favorite-group,
	.favorite {
		padding-left: 28px;
	}
	.favorite.nested .dot {
		margin-left: 22px;
	}
	/* The count makes room for the start and stop button where that button shows: on hover, or
	   when it has the keyboard focus. A click on the group leaves the count in place. */
	@media (hover: hover) {
		.pin:hover .favorite-group .count {
			visibility: hidden;
		}
	}
	.pin:has(.side:focus-visible) .favorite-group .count {
		visibility: hidden;
	}
	.pin .all {
		font-size: 11px;
	}
	.favorite .dot {
		flex: none;
		width: 8px;
		height: 8px;
		margin: 0 6px;
		border: 1.5px solid var(--text-muted);
		border-radius: 50%;
	}
	.favorite.on .dot {
		border-color: var(--ok);
		background: var(--ok);
	}
	.pin {
		position: relative;
		display: flex;
		align-items: center;
	}
	.pin > button:first-child {
		flex: 1;
		min-width: 0;
	}
	.pin .side {
		position: absolute;
		right: 6px;
		width: 22px;
		padding: 0;
		opacity: 0;
		background: none;
		color: var(--text-muted);
	}
	.pin:hover .side,
	.pin .side:focus-visible {
		opacity: 1;
	}
	.pin .side:hover {
		color: var(--text);
	}
	nav {
		position: relative;
		display: flex;
		flex-direction: column;
		min-height: 0;
		border-right: 1px solid var(--border);
		background: var(--surface-1);
	}
	.resize {
		display: none;
		position: absolute;
		z-index: 2;
		top: 0;
		bottom: 0;
		/* Mostly outside the sidebar, so it stays clear of the list's scrollbar. */
		right: -6px;
		width: 8px;
		cursor: col-resize;
		touch-action: none;
	}
	.resize:hover,
	.resize:focus-visible {
		outline: none;
		background: linear-gradient(to right, transparent 1px, var(--accent) 1px, var(--accent) 3px, transparent 3px);
	}
	/* Narrower windows keep the sidebar at its fixed size or fold it into icons. */
	@media (min-width: 1101px) {
		.resize {
			display: block;
		}
	}
	.brand {
		display: flex;
		align-items: center;
		gap: 10px;
		height: 48px;
		flex: none;
		padding: 0 22px;
		font-size: 22px;
		font-weight: 700;
		letter-spacing: -0.045em;
	}
	.version {
		margin-left: auto;
		font-size: 11px;
		font-weight: 500;
		letter-spacing: 0;
		color: var(--text-muted);
	}
	.list {
		position: relative;
		display: flex;
		flex: 1;
		flex-direction: column;
		min-height: 0;
	}
	.scroll {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		padding: 4px 14px 12px;
	}
	.shade {
		position: absolute;
		right: 0;
		bottom: 0;
		left: 0;
		height: 40px;
		background: linear-gradient(to bottom, transparent, var(--surface-1));
		opacity: 0;
		transition: opacity 0.15s;
		pointer-events: none;
	}
	.shade.on {
		opacity: 1;
	}
	h3.first {
		margin-top: 8px;
	}
	hr {
		margin: 8px 12px;
		border: none;
		border-top: 1px solid var(--border);
	}
	h3 {
		margin: 16px 12px 6px;
		font-size: 10.5px;
		font-weight: 650;
		letter-spacing: 0.1em;
		text-transform: uppercase;
		color: var(--text-muted);
	}
	button {
		display: flex;
		align-items: center;
		gap: 11px;
		width: 100%;
		padding: 8px 12px;
		border: none;
		border-radius: 7px;
		background: none;
		color: var(--text-muted);
		font-size: 13px;
		text-align: left;
	}
	.saved {
		padding-left: 24px;
	}
	button:hover {
		background: var(--surface-2);
		color: var(--text);
	}
	button.active {
		background: color-mix(in srgb, var(--accent) 13%, var(--surface-1));
		color: var(--accent-strong);
		font-weight: 650;
	}
	.label {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	/* The command shows on hover only, so it takes no room from the label. */
	.hint {
		display: none;
		flex: none;
		max-width: 50%;
		font-size: 10.5px;
		font-weight: 400;
		color: var(--text-muted);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	@media (min-width: 1101px) {
		button:hover .hint,
		button:focus-visible .hint {
			display: inline;
		}
	}
	.badge {
		flex: none;
		padding: 0 7px;
		border-radius: 999px;
		background: var(--accent);
		color: var(--on-accent);
		font-size: 11px;
		font-weight: 600;
	}
	.bottom {
		flex: none;
		padding: 10px 14px 14px;
		border-top: 1px solid var(--border-subtle);
	}
	.keys {
		position: relative;
		display: grid;
		gap: 4px;
		margin-bottom: 8px;
		padding: 10px 28px 10px 12px;
		border: 1px solid var(--border);
		border-radius: 8px;
		font-size: 11.5px;
		color: var(--text-muted);
	}
	.keys strong {
		display: flex;
		align-items: center;
		gap: 7px;
		color: var(--text);
		font-size: 12px;
	}
	.keys .dismiss {
		position: absolute;
		top: 4px;
		right: 4px;
		width: 24px;
		height: 24px;
		justify-content: center;
		padding: 0;
	}
	kbd {
		padding: 0 4px;
		border: 1px solid var(--border);
		border-radius: 4px;
		font-family: var(--mono);
		font-size: 10.5px;
	}

	/* Short windows keep the list and drop the reminder. */
	@media (max-height: 1000px) {
		.keys {
			display: none;
		}
	}
	/* A small laptop window keeps the labels in a narrower sidebar. */
	@media (min-width: 901px) and (max-width: 1100px) {
		.brand {
			padding: 0 16px;
		}
		.version,
		.hint {
			display: none;
		}
		.scroll,
		.bottom {
			padding-left: 8px;
			padding-right: 8px;
		}
		button {
			gap: 9px;
			padding: 7px 10px;
		}
		h3 {
			margin-left: 10px;
		}
	}
	/* Between a phone and a small laptop only the icons stay, with the labels in the tooltips. */
	@media (min-width: 721px) and (max-width: 900px) {
		.brand {
			justify-content: center;
			padding: 0;
		}
		.brand span,
		.keys,
		.label,
		.hint {
			display: none;
		}
		/* The group titles become lines between the groups. */
		h3 {
			height: 1px;
			margin: 10px 8px;
			overflow: hidden;
			background: var(--border-subtle);
			font-size: 0;
		}
		.scroll,
		.bottom {
			padding-left: 6px;
			padding-right: 6px;
		}
		button {
			justify-content: center;
			padding: 9px 0;
		}
		.saved,
		.pin .favorite-group,
		.favorite {
			padding-left: 0;
		}
		/* No room for a count on each group: its tooltip says it, and Favorites keeps the total. */
		.pin .favorite-group .count {
			display: none;
		}
		.badge {
			position: absolute;
			margin: 0;
			transform: translate(12px, -10px);
			font-size: 10px;
			padding: 0 5px;
		}
		button {
			position: relative;
		}
	}
	/* In a narrow window the sidebar is a drawer, which shows the brand in its own bar. */
	@media (max-width: 720px) {
		nav {
			flex: 1;
			border-right: 0;
		}
		.brand,
		.keys {
			display: none;
		}
	}
	/* On a touch screen: no keys to explain, and no unpin button that shows only on hover, where
	   a tap meant for the pin could hit it. The page's pin button unpins. */
	@media (hover: none) and (pointer: coarse) {
		.help,
		.pin .side {
			display: none;
		}
		button {
			min-height: 44px;
			font-size: 15px;
		}
		.keys .dismiss {
			width: 36px;
			height: 36px;
			min-height: 0;
		}
	}
	/* The brand keeps in line with the header, which is taller for a finger. */
	@media (min-width: 721px) and (hover: none) and (pointer: coarse) {
		.brand {
			height: 64px;
		}
	}
</style>
