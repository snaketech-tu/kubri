<script lang="ts">
	import { tick, untrack } from 'svelte';
	import { SvelteSet } from 'svelte/reactivity';
	import { plural, t } from '../i18n';
	import { every } from '../poll';
	import { backend, type ContextSettings, type FleetCluster, type KindPulse, type ResourceRef } from '../api';
	import { eachLimited, listingTooltip, workloads } from '../fleet';
	import {
		categoryOf,
		filterEntries,
		groupEntries,
		healthOf,
		loadFleetPrefs,
		saveFleetPrefs,
		shareOf,
		sortEntries,
		sourcesOf,
		summaryOf,
		tallyOf,
		type FleetCategory,
		type FleetEntry,
		type FleetFilter,
		type FleetPrefs,
		type FleetSort
	} from '../fleet-view';
	import { errorMessage, relative } from '../format';
	import { forControl, focusForKeys } from '../keys';
	import { lightDismiss } from '../dismiss';
	import { actionFor, type MenuAction } from '../menu';
	import { reach } from '../reach.svelte';
	import { nearestVertically } from '../roving';
	import { session } from '../session.svelte';
	import { app, findResource } from '../state.svelte';
	import AddContextsDialog from './AddContextsDialog.svelte';
	import ContextSettingsForm from './ContextSettingsForm.svelte';
	import FleetCard from './FleetCard.svelte';
	import HealthIcon from './HealthIcon.svelte';
	import Icon from './Icon.svelte';
	import LocalClusterDialog from './LocalClusterDialog.svelte';
	import PageHeader from './PageHeader.svelte';
	import SearchField from './SearchField.svelte';
	import Select from './Select.svelte';

	/** Checked again while the page is open. */
	const REFRESH_MS = 120_000;
	/** Contexts checked at once; each gives up after ten seconds on its own. */
	const AT_ONCE = 6;

	let found = $state<Record<string, FleetCluster>>({});
	/** Why a context could not be asked at all, such as a broken kubeconfig. */
	let failed = $state<Record<string, string>>({});
	/** Contexts being asked now. */
	const asking = new SvelteSet<string>();
	/** Contexts the running round has yet to ask. */
	const queued = new SvelteSet<string>();
	/** The newest check of each context, so that an older answer does not replace a newer one. */
	const newest: Record<string, number> = {};
	let asks = 0;
	let checking = $state(false);
	/** Counts the rounds, so that Cancel leaves the rest of one unasked. */
	let round = 0;
	let progress = $state({ done: 0, total: 0 });
	let checked = $state(0);
	let now = $state(Date.now());
	let adding = $state(false);
	let localCluster = $state(false);
	let localAllowed = $state(false);
	/** The context whose settings are open. */
	let editing = $state<string | null>(null);
	/** The kubeconfig file of each context, and how many files Kubri reads. */
	let sources = $state<Record<string, string>>({});
	let files = $state(0);
	let query = $state('');
	let filter = $state<FleetFilter>('all');
	let prefs = $state<FleetPrefs>(loadFleetPrefs());
	let search = $state<HTMLInputElement>();
	let page = $state<HTMLElement>();

	const contexts = $derived(app.contexts.map((c) => c.name));
	/** The same contexts again, such as after the kubeconfig is read anew, start no new round. */
	const contextList = $derived(contexts.join('\n'));
	const entries = $derived<FleetEntry[]>(
		app.contexts.map(({ name, server }) => {
			const settings = app.prefs.contextSettingsOf(name);
			return {
				name,
				title: app.prefs.contextName(name),
				label: settings.production ? settings.label || t('Production') : settings.label,
				production: settings.production,
				cluster: found[name] ?? null,
				failed: failed[name] ?? null,
				manual: settings.manualCheck,
				checking: asking.has(name) || queued.has(name),
				server
			};
		})
	);
	/** Settings are kept on the computer Kubri runs on, out of reach of a remote device. */
	const settable = $derived(!session.remote);
	/**
	 * The kubeconfig files and the contexts added in Kubri are the computer's: neither a remote
	 * device nor a person on a Kubri shared by a team reads or changes them.
	 */
	const ownFiles = $derived(!session.remote && !session.person);
	const shown = $derived(sortEntries(filterEntries(entries, filter, query), prefs.sort));
	const groups = $derived(prefs.group ? groupEntries(shown) : [{ label: '', entries: shown }]);
	const tally = $derived(tallyOf(entries));

	const SORTS: { value: FleetSort; label: string }[] = [
		{ value: 'name', label: t('Name') },
		{ value: 'problems', label: t('Problems first') },
		{ value: 'production', label: t('Production first') },
		{ value: 'cpu', label: t('CPU reserved') },
		{ value: 'memory', label: t('Memory reserved') }
	];
	/** The pills, in the order they show. */
	const PILLS: { key: Exclude<FleetFilter, 'all'>; text: (n: number) => string }[] = [
		{ key: 'ok', text: (n) => t('{ok} healthy', { ok: n }) },
		{ key: 'limited', text: (n) => t('{limited} with limited access', { limited: n }) },
		{ key: 'warning', text: (n) => t('{warning} need a look', { warning: n }) },
		{ key: 'failed', text: (n) => t('{failed} with failing workloads', { failed: n }) },
		{ key: 'unreachable', text: (n) => t('{unreachable} unreachable', { unreachable: n }) },
		{ key: 'signIn', text: (n) => plural(n, '{n} needs a sign-in', '{n} need a sign-in') },
		{ key: 'notChecked', text: (n) => t('{n} not checked', { n }) }
	];

	function setPrefs(change: Partial<FleetPrefs>) {
		prefs = { ...prefs, ...change };
		saveFleetPrefs(prefs);
	}

	/**
	 * Asks the cluster of `name` how it is, and tells the context switcher too. Only the newest
	 * check of a context still in the kubeconfig counts.
	 */
	async function ask(name: string) {
		const mine = ++asks;
		newest[name] = mine;
		asking.add(name);
		queued.delete(name);
		const current = () => newest[name] === mine && contexts.includes(name);
		try {
			const cluster = await backend.call('fleetCluster', { context: name });
			if (!current()) return;
			found[name] = cluster;
			failed = without(failed, name);
			reach.record(name, cluster);
		} catch (err) {
			if (!current()) return;
			failed[name] = errorMessage(err);
			found = without(found, name);
			reach.failed(name, failed[name]);
		} finally {
			if (newest[name] === mine) asking.delete(name);
		}
	}

	/** Checks every context but those checked only when asked, a few at once. */
	async function check() {
		if (checking) return;
		const mine = ++round;
		const names = contexts.filter((name) => !app.prefs.contextSettingsOf(name).manualCheck);
		checking = true;
		progress = { done: 0, total: names.length };
		names.forEach((name) => queued.add(name));
		try {
			await eachLimited(names, AT_ONCE, async (name) => {
				if (mine !== round) return;
				queued.delete(name);
				if (!asking.has(name)) await ask(name);
				if (mine === round) progress.done++;
			});
			if (mine === round && names.length) checked = now = Date.now();
		} finally {
			if (mine === round) checking = false;
		}
	}

	/** Stops a round: the clusters being asked answer, the others are not asked. */
	function cancel() {
		round++;
		checking = false;
		queued.clear();
	}

	/** Checks one context, unless it is being checked. */
	function checkOne(name: string) {
		if (!asking.has(name)) void ask(name);
	}

	$effect(() => {
		if (!contextList) return;
		// Untracked: check() reads and sets `checking`, which would start the next round as soon as
		// one ends, asking every cluster again and again.
		void untrack(check);
		const stop = every(REFRESH_MS, check);
		const clock = setInterval(() => (now = Date.now()), 10_000);
		return () => {
			stop();
			clearInterval(clock);
			cancel();
		};
	});

	// Files, local clusters and port-forwards are on the computer, out of reach of a remote device.
	$effect(() => {
		if (!ownFiles) return;
		void contextList;
		void backend.call('kubeconfigFiles').then(
			(list) => {
				sources = sourcesOf(list);
				files = list.filter((f) => !f.missing).length;
			},
			() => {
				sources = {};
				files = 0;
			}
		);
	});
	$effect(() => {
		if (session.remote) return;
		void app.refreshForwards();
		void backend.call('localClusters').then(
			(clusters) => (localAllowed = clusters.allowed),
			() => (localAllowed = false)
		);
	});

	/** Connects to `name` unless Kubri is connected to it; true when it is now. */
	async function connectTo(name: string): Promise<boolean> {
		if (app.cluster?.context !== name) await app.switchContext(name);
		return app.cluster?.context === name;
	}

	async function open(name: string) {
		if (await connectTo(name)) app.showPulses();
	}

	/** Opens a list of `name` across its namespaces; with `attention`, only the rows that need a look. */
	async function openList(name: string, ref: ResourceRef, filterText = '', attention = false) {
		if (!(await connectTo(name))) return;
		const resource = findResource(app.resources, ref);
		if (!resource) {
			app.toast(t('{plural} is not served by this cluster', { plural: ref.plural }), 'bad');
			return;
		}
		app.open(resource, 'all', filterText);
		// Not the row of the context's remembered place, which connecting may have asked for.
		app.cursorRequest = null;
		// Only for the list opened now: an unsaved draft may have kept it from opening.
		if (attention && app.page === 'resources' && app.selected?.plural === resource.plural) app.attentionRequest = true;
	}

	async function remove(name: string) {
		try {
			const was = app.cluster;
			await app.takeContexts(await backend.call('removeContext', { name }), was);
			found = without(found, name);
			app.toast(t('Removed {name} from Kubri', { name }));
		} catch (err) {
			app.toast(errorMessage(err), 'bad');
		}
	}

	async function setManual(name: string, manual: boolean) {
		const settings = app.prefs.contextSettingsOf(name);
		const saved = await app.prefs.setContextSettings(name, { ...settings, manualCheck: manual });
		if (saved) checkAfterSaving(name, settings);
	}

	/**
	 * Checks a context again once a change of what a check counts is saved, or once it is
	 * checked automatically again. A check still running asked with the old settings, so this
	 * one replaces it.
	 */
	function checkAfterSaving(name: string, before: ContextSettings) {
		const after = app.prefs.contextSettingsOf(name);
		if (after.manualCheck) return;
		const counted = after.namespaces.join() !== before.namespaces.join() || after.namespaceSelector !== before.namespaceSelector;
		if (counted || before.manualCheck) void ask(name);
	}

	/**
	 * What a cluster's menu offers; the keys work on the card that has the focus. Where to go is
	 * what one comes for, so it stays open in the menu rather than folded away.
	 */
	function actionsFor(name: string): MenuAction[] {
		const manual = app.prefs.contextSettingsOf(name).manualCheck;
		const here = app.cluster?.context === name;
		const actions: MenuAction[] = [
			{ group: 'View', label: here ? t('Show its overview') : t('Connect and show its overview'), keys: ['Enter'], hint: 'enter', primary: 1, run: () => void open(name) },
			{ group: 'View', label: t('Pods that need a look'), keys: [], primary: 2, run: () => void openList(name, { group: '', version: 'v1', plural: 'pods' }, '', true) },
			{ group: 'View', label: t('Warning events'), keys: [], primary: 3, run: () => void openList(name, { group: '', version: 'v1', plural: 'events' }, 'Warning') },
			{ group: 'Change', label: t('Check again'), keys: ['r'], run: () => checkOne(name) }
		];
		if (!settable) return actions;
		return [
			...actions,
			{ group: 'Change', label: t('Context settings…'), keys: ['e'], run: () => (editing = name) },
			{
				group: 'Change',
				label: manual ? t('Check automatically') : t('Check only when asked'),
				keys: [],
				run: () => void setManual(name, !manual)
			}
		];
	}

	function openMenu(e: MouseEvent, name: string) {
		const button = e.currentTarget instanceof HTMLElement && e.type === 'click' ? e.currentTarget.getBoundingClientRect() : null;
		app.menu = button
			? { actions: actionsFor(name), x: button.right, y: button.bottom + 4, align: 'right' }
			: { actions: actionsFor(name), x: e.clientX, y: e.clientY };
	}

	function closeEditor() {
		// A field being typed in saves as it loses the focus, so Esc keeps what was typed too.
		const typing = document.activeElement;
		if (typing instanceof HTMLInputElement && typing.closest('dialog')) typing.blur();
		editing = null;
	}
	function modal(dialog: HTMLDialogElement) {
		const previous = document.activeElement as HTMLElement | null;
		dialog.showModal();
		return () => previous?.focus();
	}

	// The page's dialogs own the keyboard, as the app's own do.
	$effect(() => {
		app.pageDialogOpen = adding || localCluster || editing !== null;
		return () => {
			app.pageDialogOpen = false;
		};
	});

	// Keys: arrows between the clusters as they sit on the page, / to search, the menu's keys on a cluster.
	const cards = () => [...(page?.querySelectorAll<HTMLElement>('[data-card]') ?? [])];
	function focusCard(card: HTMLElement | undefined) {
		const button = card?.querySelector<HTMLElement>('.open');
		if (button) focusForKeys(button);
		card?.scrollIntoView({ block: 'nearest' });
	}
	const STEPS: Record<string, 'left' | 'right' | 'up' | 'down'> = {
		ArrowLeft: 'left',
		h: 'left',
		ArrowRight: 'right',
		l: 'right',
		ArrowUp: 'up',
		k: 'up',
		ArrowDown: 'down',
		j: 'down'
	};
	function move(direction: 'left' | 'right' | 'up' | 'down') {
		const all = cards();
		const at = all.findIndex((c) => c.contains(document.activeElement));
		if (at === -1) {
			focusCard(all[0]);
			return;
		}
		const across = direction === 'left' ? -1 : direction === 'right' ? 1 : 0;
		const next = across
			? Math.max(0, Math.min(all.length - 1, at + across))
			: nearestVertically(all.map((c) => c.getBoundingClientRect()), at, direction === 'down');
		if (next !== null) focusCard(all[next]);
	}

	/** The cluster whose card or row has the focus. */
	const focusedCluster = () => (document.activeElement as HTMLElement | null)?.closest<HTMLElement>('[data-card]')?.dataset.card;

	function onCardKey(e: KeyboardEvent, name: string): boolean {
		if (e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey)) {
			const box = document.activeElement?.getBoundingClientRect();
			app.menu = { actions: actionsFor(name), x: box?.left ?? 0, y: (box?.bottom ?? 0) + 4 };
			return true;
		}
		const action = e.key === 'Enter' ? undefined : actionFor(actionsFor(name), e.key);
		action?.run();
		return !!action;
	}

	function handleKey(e: KeyboardEvent): boolean {
		if (e.target === search) {
			if (e.key !== 'ArrowDown') return false;
			focusCard(cards()[0]);
			return true;
		}
		if (forControl(e)) return false;
		if (e.key === '/') {
			search?.focus();
			search?.select();
			return true;
		}
		const name = focusedCluster();
		if (name && onCardKey(e, name)) return true;
		const direction = e.shiftKey ? undefined : STEPS[e.key];
		if (direction) move(direction);
		return !!direction;
	}

	function onkeydown(e: KeyboardEvent) {
		if (e.defaultPrevented || app.overlayOpen || e.ctrlKey || e.metaKey || e.altKey) return;
		if (handleKey(e)) e.preventDefault();
	}

	function pick(key: Exclude<FleetFilter, 'all'>) {
		filter = filter === key ? 'all' : key;
		void tick().then(() => page?.querySelector<HTMLElement>(`[data-pill="${key}"]`)?.focus());
	}

	/** `record` without `key`. */
	const without = <T,>(record: Record<string, T>, key: string): Record<string, T> =>
		Object.fromEntries(Object.entries(record).filter(([k]) => k !== key));
	const counted = (k: KindPulse | null | undefined) => (k && !k.error ? `${k.ok}/${k.total}` : '—');
	const shareText = (share: number | null) => (share === null ? '—' : `${Math.round(share * 100)}%`);
	const pillHealth = (key: FleetCategory) => healthOf(key);
</script>

<svelte:window {onkeydown} />

<section class="page" bind:this={page}>
	<PageHeader
		crumbs={[t('Clusters')]} prefix="none"
		title={t('Clusters')}
		count={contexts.length}
		subtitle={t('Every context in your kubeconfig, checked side by side without connecting to it')}
	>
		{#snippet tools()}
			{#if checking}
				<span class="muted small" role="status">{t('Checking {done} of {total}…', progress)}</span>
				<button class="btn" onclick={cancel}>{t('Cancel')}</button>
			{:else}
				{#if checked}<span class="muted small">{t('Checked {when}', { when: relative(new Date(checked).toISOString(), now) })}</span>{/if}
				<button class="btn" onclick={check}>{t('Check again')}</button>
			{/if}
			{#if ownFiles}
				<button class="btn" onclick={() => (adding = true)}>{t('Add clusters…')}</button>
				<button class="btn" onclick={() => (app.kubeconfigFilesOpen = true)}>{t('Kubeconfig files…')}</button>
			{/if}
			{#if !session.remote && localAllowed}<button class="btn" onclick={() => (localCluster = true)}>{t('Start a cluster…')}</button>{/if}
		{/snippet}
	</PageHeader>

	{#if !contexts.length}
		<p class="muted">{t('No contexts in your kubeconfig.')}</p>
	{:else}
		<div class="toolbar">
			<SearchField bind:value={query} bind:input={search} label={t('Find a cluster')} placeholder={t('Name, label or server…')} />
			<Select value={prefs.sort} options={SORTS} onchange={(sort: FleetSort) => setPrefs({ sort })} aria-label={t('Sort by')} compact />
			<button class="btn" class:on={prefs.group} aria-pressed={prefs.group} onclick={() => setPrefs({ group: !prefs.group })}>
				{t('Group by label')}
			</button>
			<span class="layout" role="group" aria-label={t('Show as')}>
				<button class="btn" class:on={prefs.layout === 'cards'} aria-pressed={prefs.layout === 'cards'} onclick={() => setPrefs({ layout: 'cards' })}>
					{t('Cards')}
				</button>
				<button class="btn" class:on={prefs.layout === 'table'} aria-pressed={prefs.layout === 'table'} onclick={() => setPrefs({ layout: 'table' })}>
					{t('Table')}
				</button>
			</span>
		</div>
		<p class="pills" role="group" aria-label={t('Show only')}>
			{#each PILLS as pill (pill.key)}
				{#if tally[pill.key] || filter === pill.key}
					{@const health = pillHealth(pill.key)}
					<button class="pill" data-pill={pill.key} aria-pressed={filter === pill.key} onclick={() => pick(pill.key)}>
						{#if health}<HealthIcon {health} />
						{:else if pill.key === 'limited'}<Icon name="lock" size={12} />
						{:else}<Icon name="pending" size={13} />{/if}
						{pill.text(tally[pill.key])}
					</button>
				{/if}
			{/each}
			{#if filter !== 'all' || query}
				<button class="pill clear" onclick={() => ((filter = 'all'), (query = ''))}>{t('Show all {n}', { n: contexts.length })}</button>
			{/if}
		</p>

		{#if !shown.length}
			<p class="muted">{t('No cluster matches.')}</p>
		{/if}
		{#each groups as group (group.label)}
			{#if prefs.group}
				<h2 class="group">{group.label || t('No label')} <span class="count">{group.entries.length}</span></h2>
			{/if}
			{#if prefs.layout === 'cards'}
				<div class="grid">
					{#each group.entries as entry (entry.name)}
						<FleetCard
							{entry}
							source={sources[entry.name] ?? null}
							showSource={files > 1}
							busy={asking.has(entry.name)}
							onopen={() => open(entry.name)}
							onmenu={(e: MouseEvent) => openMenu(e, entry.name)}
							oncheck={() => checkOne(entry.name)}
							onedit={settable ? () => (editing = entry.name) : undefined}
							onremove={ownFiles ? () => remove(entry.name) : undefined}
						/>
					{/each}
				</div>
			{:else}
				<div class="table-wrap">
					<table>
						<thead>
							<tr>
								<th>{t('Cluster')}</th>
								<th>{t('State')}</th>
								<th>{t('Version')}</th>
								<th class="num">{t('Nodes')}</th>
								<th class="num">{t('Pods')}</th>
								<th class="num">{t('Workloads')}</th>
								<th class="num">{t('CPU')}</th>
								<th class="num">{t('Memory')}</th>
								<th class="num">{t('Latency')}</th>
								<th><span class="hidden">{t('Actions')}</span></th>
							</tr>
						</thead>
						<tbody>
							{#each group.entries as entry (entry.name)}
								{@const c = entry.cluster}
								{@const nodes = c?.kinds.find((k) => k.kind === 'Node')}
								{@const pods = c?.kinds.find((k) => k.kind === 'Pod')}
								{@const work = c ? workloads(c.kinds) : null}
								{@const category = categoryOf(entry)}
								{@const health = healthOf(category)}
								{@const stateTip = c?.error ?? entry.failed ?? listingTooltip(c)}
								{@const color = app.prefs.contextSettingsOf(entry.name).color}
								<tr
									data-card={entry.name}
									class:current={app.cluster?.context === entry.name}
									oncontextmenu={(e) => {
										e.preventDefault();
										openMenu(e, entry.name);
									}}
								>
									<td>
										<span class="title">
										<button class="open" onclick={() => open(entry.name)} disabled={!!app.connecting} title={sources[entry.name] ?? entry.name}>
											{#if color}<span class="swatch" style:background={color} aria-hidden="true"></span>{/if}
											{entry.title}
										</button>
										{#if entry.label}<span class="tag" class:prod={entry.production}>{entry.label}</span>{/if}
										</span>
									</td>
									<td class="state {category === 'limited' ? 'limited' : (health ?? '')}" title={stateTip}>
										<span class="state-cell">
											{#if health}<HealthIcon {health} size={11} />
											{:else if category === 'limited'}<Icon name="lock" size={12} />
											{:else}<Icon name="pending" size={13} />{/if}
											{summaryOf(entry)}
										</span>
									</td>
									<td class="mono">{c?.version ?? '—'}</td>
									<td class="num" class:missing={!!nodes?.error} title={nodes?.error ?? undefined}>{counted(nodes)}</td>
									<td class="num" class:missing={!!pods?.error} title={pods?.error ?? undefined}>{counted(pods)}</td>
									<td class="num" class:missing={!!work?.error} title={work?.error ?? undefined}>{counted(work)}</td>
									<td class="num">{shareText(shareOf(c, 'cpu'))}</td>
									<td class="num">{shareText(shareOf(c, 'memory'))}</td>
									<td class="num">{c?.version ? `${c.millis} ms` : '—'}</td>
									<td class="end">
										<button class="more" onclick={(e) => openMenu(e, entry.name)} aria-label={t('Actions for {name}', { name: entry.title })} title={t('Actions (right click, Shift+F10)')}>⋯</button>
									</td>
								</tr>
							{/each}
						</tbody>
					</table>
				</div>
			{/if}
		{/each}
		<p class="muted small foot">{t('Meters show what pods on the nodes reserve of what the nodes can hold. Opening a cluster connects Kubri to it.')}</p>
	{/if}
</section>

{#if adding}
	<AddContextsDialog
		onclose={(names: string[]) => {
			adding = false;
			if (names.length) void check();
		}}
	/>
{/if}
{#if localCluster}<LocalClusterDialog onclose={() => (localCluster = false)} />{/if}
{#if editing}
	{@const name = editing}
	<dialog
		{@attach lightDismiss}
		{@attach modal}
		class="dialog"
		aria-label={t('Context settings')}
		oncancel={(e) => {
			e.preventDefault();
			closeEditor();
		}}
	>
		<h2>{t('Settings for')} <strong>{app.prefs.contextName(name)}</strong></h2>
		<ContextSettingsForm context={name} namespaces={name === app.cluster?.context ? app.namespaces : []} onsaved={(before: ContextSettings) => checkAfterSaving(name, before)} />
		<p class="muted small">{t("Kept in Kubri's settings file; the kubeconfig is never changed.")}</p>
		<div class="buttons">
			<button type="button" class="primary" onclick={closeEditor}>{t('Done')}</button>
		</div>
	</dialog>
{/if}

<style>
	.page {
		display: flex;
		flex-direction: column;
		min-height: 0;
		min-width: 0;
		padding: 0 24px 20px;
		overflow: auto;
	}
	.muted {
		color: var(--text-muted);
	}
	.small {
		font-size: 12px;
	}
	.mono {
		font-family: var(--mono);
	}
	.toolbar {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		margin: 0 0 10px;
	}
	.toolbar :global(.search) {
		flex: 1 1 220px;
		max-width: 360px;
		min-height: 32px;
	}
	.layout {
		display: inline-flex;
		gap: 4px;
	}
	.pills {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
		margin: 0 0 12px;
		min-height: 26px;
	}
	.pill {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		padding: 3px 10px;
		border: 1px solid var(--border);
		border-radius: 999px;
		background: var(--surface-1);
		color: var(--text);
		font-size: 13px;
	}
	.pill:hover {
		border-color: var(--text-muted);
	}
	.pill[aria-pressed='true'] {
		border-color: var(--accent);
		background: color-mix(in srgb, var(--accent) 12%, var(--surface-1));
		color: var(--accent-strong);
	}
	.pill :global(svg.icon) {
		color: var(--text-muted);
	}
	.pill[aria-pressed='true'] :global(svg.icon) {
		color: inherit;
	}
	.pill.clear {
		border-style: dashed;
		color: var(--text-muted);
	}
	.group {
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 14px 0 8px;
		font-size: 13px;
		font-weight: 650;
		color: var(--text-muted);
	}
	.count {
		font-weight: 500;
	}
	.grid {
		display: grid;
		/* A few contexts use the width; many wrap into columns of at least 300px. */
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 300px), 560px));
		gap: 14px;
	}
	.table-wrap {
		/* Holds the hidden header label too, so it scrolls with the table instead of widening the page. */
		position: relative;
		overflow-x: auto;
		border: 1px solid var(--border);
		border-radius: 10px;
		background: var(--surface-1);
	}
	table {
		width: 100%;
		border-collapse: collapse;
		font-size: 13px;
	}
	th {
		padding: 7px 10px;
		border-bottom: 1px solid var(--border);
		color: var(--text-muted);
		font-size: 11.5px;
		font-weight: 650;
		text-align: left;
		white-space: nowrap;
	}
	td {
		padding: 6px 10px;
		border-bottom: 1px solid var(--border-subtle);
		white-space: nowrap;
	}
	tbody tr:last-child td {
		border-bottom: none;
	}
	tbody tr:hover {
		background: var(--surface-2);
	}
	tr.current .open {
		color: var(--accent-strong);
	}
	.num {
		text-align: right;
		font-variant-numeric: tabular-nums;
	}
	.num.missing {
		color: var(--text-muted);
	}
	.title {
		display: flex;
		align-items: center;
		gap: 8px;
		max-width: 320px;
	}
	.open {
		display: inline-flex;
		align-items: center;
		gap: 7px;
		min-width: 0;
		padding: 0;
		border: none;
		background: none;
		color: inherit;
		font: inherit;
		font-weight: 650;
		overflow: hidden;
		text-overflow: ellipsis;
		text-align: left;
	}
	.open:not(:disabled) {
		cursor: pointer;
	}
	.swatch {
		flex: none;
		width: 9px;
		height: 9px;
		border-radius: 50%;
	}
	.tag {
		padding: 1px 7px;
		border-radius: 999px;
		background: var(--surface-2);
		color: var(--text-muted);
		font-size: 11px;
		font-weight: 650;
	}
	.tag.prod {
		background: color-mix(in srgb, var(--bad) 12%, var(--surface-1));
		color: var(--bad);
	}
	.state-cell {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.state.failed {
		color: var(--bad);
	}
	.state.warning {
		color: var(--warn);
	}
	.state.limited {
		color: var(--text-muted);
	}
	.end {
		width: 1%;
	}
	.more {
		width: 28px;
		height: 24px;
		padding: 0;
		border: 1px solid transparent;
		border-radius: 6px;
		background: none;
		color: var(--text-muted);
		font-size: 16px;
		line-height: 1;
	}
	.more:hover,
	.more:focus-visible {
		border-color: var(--border);
		background: var(--surface-2);
		color: var(--text);
	}
	.hidden {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip-path: inset(50%);
	}
	.foot {
		margin-top: 14px;
	}
	.dialog {
		position: fixed;
		inset: 0;
		z-index: 51;
		width: min(560px, calc(100vw - 32px));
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
	.dialog h2 {
		margin: 0 0 12px;
		font-size: 17px;
		font-weight: 500;
	}
	.buttons {
		display: flex;
		justify-content: flex-end;
		gap: 8px;
		margin-top: 12px;
	}
	.buttons .primary {
		padding: 7px 12px;
		border: 1px solid var(--accent);
		border-radius: 8px;
		background: var(--accent);
		color: var(--on-accent);
	}
	@media (max-width: 640px) {
		.page {
			padding: 0 16px 16px;
		}
	}
	/* Touch screens: targets a finger can hit. */
	@media (hover: none) and (pointer: coarse) {
		.pill {
			min-height: 36px;
			padding-inline: 12px;
		}
		.more {
			width: 40px;
			height: 40px;
		}
	}
</style>
