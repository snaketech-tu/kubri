<script lang="ts">
	import { plural, t } from '../i18n';
	import { coreText } from '../i18n/errors';
	import { forControl } from '../keys';
	import { follow } from '../roving';
	import { tick } from 'svelte';
	import { copyForward, forwardLink, forwardScheme, openForward, reconnectPortForward, saveFile, stopPortForward, stopPortForwards, writeClipboard } from '../actions';
	import type { FavoriteForward, PortForwardInfo } from '../api';
	import { age, errorMessage } from '../format';
	import { envName, envText, type EnvFormat, type EnvForward } from '../forward-env';
	import { exportFavorites as favoritesFile } from '../forward-import';
	import { lastEnd, movedFrom, toPod, trafficShort, trafficText } from '../forwards';
	import type { MenuAction } from '../menu';
	import { storedList, store } from '../storage';
	import { app, byStack, favoriteKey, favoriteMatches, matchesFilter, sharedPorts, stackNames, type FavoriteGroup } from '../state.svelte';
	import PageHeader from './PageHeader.svelte';
	import Phrase from './Phrase.svelte';
	import SearchField from './SearchField.svelte';

	let cursorId = $state<number | null>(null);
	let now = $state(Date.now());
	let scroller = $state<HTMLDivElement>();

	$effect(() => {
		void app.refreshForwards();
		const timer = setInterval(() => {
			now = Date.now();
			void app.refreshForwards();
		}, 2000);
		return () => clearInterval(timer);
	});

	/** Narrows the running forwards and the favorites by name, stack, target, namespace or port. */
	let filter = $state('');
	let filterInput = $state<HTMLInputElement>();

	function forwardMatches(f: PortForwardInfo) {
		const kept = app.favorites.of(f);
		return matchesFilter(filter, [kept?.name, kept?.group, f.target.resource.plural, f.target.name, f.target.namespace, f.context, f.pod, f.localPort, f.remotePort]);
	}

	const forwards = $derived(filter.trim() ? app.forwards.filter(forwardMatches) : app.forwards);
	const cursor = $derived.by(() => {
		const i = forwards.findIndex((f) => f.id === cursorId);
		return i === -1 ? 0 : i;
	});
	const current = $derived<PortForwardInfo | undefined>(forwards[cursor]);

	$effect(() => {
		void cursorId;
		void tick().then(() => {
			const row = scroller?.querySelector<HTMLElement>('tr.cursor');
			follow(row, row?.parentElement);
		});
	});

	/** A snapshot has no cluster to forward to. */
	const canStart = $derived(!!app.cluster && !app.cluster.snapshot);

	/** Asks for the namespace, the object and the port. */
	function choose() {
		if (canStart) app.dialog = { kind: 'newForward' };
	}

	/** The forwards whose whole error is shown. */
	let expanded = $state<number[]>([]);

	function toggleError(id: number) {
		expanded = expanded.includes(id) ? expanded.filter((i) => i !== id) : [...expanded, id];
	}

	/** Shows the Service, workload or pod a forward goes to. */
	function openTarget(f: PortForwardInfo) {
		void app.openObject({ ...f.target, context: f.context });
	}

	/** Shows the logs of the pod a forward uses. */
	function openLogs(f: PortForwardInfo) {
		// While it waits, its pod is the one it had, which is gone.
		if (!f.pod || f.waiting) return;
		void app.openObject({ context: f.context, resource: { group: '', version: 'v1', plural: 'pods' }, namespace: f.namespace, name: f.pod }, 'pods', 'logs');
	}

	function reconnect(f: PortForwardInfo) {
		if (!toPod(f)) void reconnectPortForward(f.id);
	}

	function move(delta: number) {
		if (!forwards.length) return;
		cursorId = forwards[Math.max(0, Math.min(forwards.length - 1, cursor + delta))].id;
	}

	/** The favorite whose name is being edited, by its key. */
	let renaming = $state<string | null>(null);
	let list = $state<HTMLElement>();

	const favorites = $derived(filter.trim() ? app.favorites.here.filter((f) => favoriteMatches(f, filter)) : app.favorites.here);
	/** Favorites by stack, the others by namespace; one namespace alone is shown without a heading. */
	const groups = $derived(byStack(favorites));
	const shared = $derived(sharedPorts(app.favorites.here));
	const stacks = $derived(stackNames(app.favorites.here));

	// Workloads may ask for forwards in their k9s annotation: looked for once per context.
	$effect(() => {
		if (app.cluster && app.resources.length) void app.favorites.discover();
	});

	const FOLDED_KEY = 'kubri.forwardGroupsFolded';
	/** The groups folded, by context and group, kept in the browser. */
	let folded = $state<string[]>(storedList<string>(FOLDED_KEY));
	const foldKey = (g: FavoriteGroup) => `${app.cluster?.context ?? ''}/${g.key}`;
	/** While filtering, every group shows what matches. */
	const isFolded = (g: FavoriteGroup) => !filter.trim() && folded.includes(foldKey(g));
	function toggleFold(g: FavoriteGroup) {
		const key = foldKey(g);
		folded = folded.includes(key) ? folded.filter((k) => k !== key) : [...folded, key];
		store(FOLDED_KEY, JSON.stringify(folded));
	}

	/** The favorite whose stack and variable name are being edited, by its key. */
	let editing = $state<string | null>(null);
	/** The stack being renamed. */
	let renamingStack = $state<string | null>(null);

	/** Saves the stack and variable name typed in, or with `save` false leaves them; the focus goes back to its button. */
	async function endEdit(f: FavoriteForward, form: HTMLFormElement, save: boolean) {
		const key = favoriteKey(f);
		if (editing !== key) return;
		const data = new FormData(form);
		const field = (name: string) => {
			const value = data.get(name);
			return typeof value === 'string' ? value : '';
		};
		editing = null;
		if (save) await app.favorites.setDetails(f, { group: field('group'), env: field('env') });
		await tick();
		list?.querySelector<HTMLButtonElement>(`button[data-stack="${CSS.escape(key)}"]`)?.focus();
	}

	/** Esc in the stack and variable fields leaves them as they were. */
	function cancelEdit(e: KeyboardEvent & { currentTarget: HTMLInputElement }, f: FavoriteForward) {
		if (e.key !== 'Escape' || !e.currentTarget.form) return;
		e.preventDefault();
		e.stopPropagation();
		void endEdit(f, e.currentTarget.form, false);
	}

	/** Saves the stack's name typed in, or with `save` false leaves it; the focus goes to the stack again. */
	async function endStackRename(stack: string, input: HTMLInputElement, save: boolean) {
		if (renamingStack !== stack) return;
		renamingStack = null;
		const hadFocus = document.activeElement === input;
		const name = input.value.trim();
		if (save && !(await app.favorites.renameStack(stack, name))) return;
		if (!hadFocus) return;
		await tick();
		const key = `stack/${save ? name : stack}`;
		list?.querySelector<HTMLButtonElement>(`button.fold[data-group="${CSS.escape(key)}"]`)?.focus();
	}

	const envOfFavorite = (f: FavoriteForward): EnvForward => ({
		env: f.env,
		name: f.target.name,
		remotePort: f.remotePort,
		address: f.address,
		localPort: f.localPort,
		scheme: forwardScheme({ ...f, context: app.cluster?.context }, f),
		path: f.path
	});
	function envOfForward(f: PortForwardInfo): EnvForward {
		const favorite = app.favorites.of(f);
		return {
			env: favorite?.env,
			name: f.target.name,
			remotePort: f.remotePort,
			address: f.address,
			localPort: f.localPort,
			scheme: forwardScheme(f, favorite),
			path: favorite?.path
		};
	}

	function copyEnv(list: EnvForward[], format: EnvFormat) {
		void writeClipboard(envText(list, format)).then(
			() => app.toast(plural(list.length, 'Copied the variables of {n} port-forward', 'Copied the variables of {n} port-forwards')),
			(err: unknown) => app.toast(errorMessage(err), 'bad')
		);
	}

	/** Copy as .env, JSON or shell exports; `primary` keeps each on a line of its own. */
	function envActions(list: () => EnvForward[]): MenuAction[] {
		const formats: [EnvFormat, string][] = [
			['dotenv', t('Copy as .env')],
			['json', t('Copy as JSON')],
			['shell', t('Copy as shell exports')]
		];
		return formats.map(([format, label], i) => ({ label, keys: [], group: '', primary: 10 + i, run: () => copyEnv(list(), format) }));
	}

	function openMenu(e: MouseEvent, actions: MenuAction[]) {
		const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
		app.menu = { actions, x: rect.right, y: rect.bottom + 4, align: 'right', hints: false };
	}

	/** What else can be done with a group of favorites, or all of them when `group` is null. */
	function groupMenu(e: MouseEvent, list: FavoriteForward[], group: FavoriteGroup | null) {
		const label = group ? (group.stack ?? group.namespace) : null;
		const actions: MenuAction[] = [
			...(group?.stack
				? [{ label: t('Rename group'), keys: [], group: 'Change', primary: 1, run: () => (renamingStack = group.stack) }]
				: []),
			{
				label: t('Copy to another context…'),
				keys: [],
				group: 'Change',
				primary: 2,
				run: () => (app.dialog = { kind: 'copyFavorites', favorites: list, label })
			},
			...envActions(() => list.map(envOfFavorite))
		];
		openMenu(e, actions);
	}

	function addFavorites() {
		if (canStart) app.dialog = { kind: 'addFavorites' };
	}

	let importPicker = $state<HTMLInputElement>();
	/** A favorites file chosen to import: the dialog shows what it adds, changes and removes. */
	function importFavorites(input: HTMLInputElement) {
		const file = input.files?.[0];
		input.value = '';
		if (file && canStart) app.dialog = { kind: 'addFavorites', file };
	}

	function exportFavorites() {
		const context = app.cluster?.context;
		if (!context) return;
		const file = `kubri-port-forwards-${context.replace(/[^\w.-]+/g, '-')}.yaml`;
		void saveFile(file, favoritesFile(app.favorites.here));
	}

	function startRename(f: FavoriteForward) {
		renaming = favoriteKey(f);
	}

	/** Saves the name typed in, or with `save` false leaves it, and gives the focus back to its button. */
	async function endRename(f: FavoriteForward, input: HTMLInputElement, save: boolean) {
		const key = favoriteKey(f);
		if (renaming !== key) return;
		renaming = null;
		const hadFocus = document.activeElement === input;
		if (save) await app.favorites.rename(f, input.value);
		if (!hadFocus) return;
		await tick();
		list?.querySelector<HTMLButtonElement>(`button[data-rename="${CSS.escape(key)}"]`)?.focus();
	}

	function selectAll(input: HTMLInputElement) {
		input.focus();
		input.select();
	}

	function onkeydown(e: KeyboardEvent) {
		if (app.overlayOpen) return;
		if (forControl(e)) return;
		const ctrl = e.ctrlKey || e.metaKey;
		const handled = (() => {
			if (ctrl && e.key.toLowerCase() === 'd') {
				if (current) void stopPortForward(current.id);
				return true;
			}
			if (ctrl || e.altKey) return false;
			switch (e.key) {
				case 'ArrowDown':
				case 'j':
					move(1);
					return true;
				case 'ArrowUp':
				case 'k':
					move(-1);
					return true;
				case 'Delete':
					if (current) void stopPortForward(current.id);
					return true;
				case 'Enter':
				case 'c':
					if (current) copyForward(current);
					return true;
				case 'o':
					if (current) openForward(current);
					return true;
				case 'b':
					if (current) app.dialog = { kind: 'benchmark', forward: current };
					return true;
				case 's':
					if (current) void app.favorites.toggle(current);
					return true;
				case 'r':
					if (current) reconnect(current);
					return true;
				case 'l':
					if (current) openLogs(current);
					return true;
				case 'F':
					choose();
					return true;
				case 'Escape':
					if (!app.details) return false;
					app.details = null;
					app.layout.maximized = false;
					return true;
				case 'f':
					if (!app.details) return false;
					app.layout.maximized = !app.layout.maximized;
					return true;
				case '/':
					filterInput?.focus();
					return true;
			}
			return false;
		})();
		if (handled) e.preventDefault();
	}
</script>

<svelte:window {onkeydown} />

<section>
	<PageHeader
		crumbs={[t('Port-forwards')]}
		title={t('Port-forwards')}
		count={forwards.length}
		subtitle={t('Local ports tunneled to pods. They keep running while you work elsewhere in Kubri, and move to another pod when theirs goes away.')}
	>
		{#snippet tools()}
			{#if app.forwards.length || app.favorites.here.length > 5 || filter}
				<div class="filter"><SearchField bind:value={filter} bind:input={filterInput} label={t('Filter port-forwards and favorites')} /></div>
			{/if}
			{#if forwards.length}
				<button class="btn" onclick={(e) => openMenu(e, envActions(() => forwards.map(envOfForward)))} title={t('Copy the addresses of the running port-forwards as environment variables')}>
					{t('Copy as…')}
				</button>
			{/if}
			{#if canStart && app.favorites.here.length}<button class="btn" onclick={exportFavorites} title={t('Save the favorites of this context as a file to share')}>{t('Export favorites')}</button>{/if}
			{#if canStart}
				<button class="btn" onclick={() => importPicker?.click()} title={t('Add or update the favorites of this context from a file you or your team exported')}>{t('Import favorites…')}</button>
				<input bind:this={importPicker} type="file" accept=".yaml,.yml,.json" hidden onchange={(e) => importFavorites(e.currentTarget)} />
				<button class="btn" onclick={addFavorites} title={t('From kubectl commands, a file or every Service of a namespace')}>{t('Add favorites…')}</button>
			{/if}
			{#if canStart && forwards.length}<button class="btn" onclick={choose} title={t('Choose a namespace, a target and a port (Shift+F)')}>{t('Start a port-forward…')}</button>{/if}
			{#if app.forwards.length > 1}<button class="btn danger" onclick={() => stopPortForwards(app.forwards.map((f) => f.id))} title={t('Stop every running port-forward, of every context')}>{t('Stop all')}</button>{/if}
		{/snippet}
	</PageHeader>

	<div class="card">
		<div class="table-wrap" bind:this={scroller}>
			{#if forwards.length}
				<table>
					<thead>
						<tr>
							<th>{t('Local')}</th>
							<th>{t('Target')}</th>
							<th>{t('Pod')}</th>
							<th>{t('Context')}</th>
							<th class="numeric">{t('Conns')}</th>
							<th>{t('Traffic')}</th>
							<th>{t('Age')}</th>
							<th></th>
						</tr>
					</thead>
					<tbody>
						{#each forwards as f, i (f.id)}
							{@const kept = app.favorites.of(f)}
							{@const favorite = !!kept}
							{@const link = forwardLink(f)}
							<tr class:cursor={i === cursor} onclick={() => (cursorId = f.id)} onfocusin={() => (cursorId = f.id)}>
								<td class="mono">
									{#if link.web}
										<a href={link.url} target="_blank" rel="noreferrer" title={t('Open in the browser (o)')}>{f.address}:{f.localPort}</a>
									{:else}
										<span title={link.url}>{f.address}:{f.localPort}</span>
									{/if}
									<button class="link" onclick={() => copyForward(f)} title={link.web ? t('Copy URL (c)') : t('Copy address (c)')}>{t('copy')}</button>
								</td>
								<td class="mono">
									{#if kept?.name}<div class="kept-name">{kept.name}</div>{/if}
									<button class="goto" onclick={() => openTarget(f)} title={t('Show its details')}>{f.target.resource.plural}/{f.target.name}</button>{f.target.namespace ? ` · ${f.target.namespace}` : ''}
								</td>
								<td class="mono">
									{#if f.waiting}
										<span class="waiting">{t('Waiting for a ready pod')}</span>
									{:else}
										<span class="ready" class:off={!f.podReady} aria-hidden="true"></span>
										<button class="goto" onclick={() => openLogs(f)} title={t('Logs of this pod (l)')}>{f.pod}</button>:{f.podPort}
										{#if !f.podReady}<span class="not-ready">{t('not ready')}</span>{/if}
									{/if}
									{#if movedFrom(f, now)}<div class="ended">{movedFrom(f, now)}</div>{/if}
									{#if f.error}
										{@const open = expanded.includes(f.id)}
										<button class="error" class:open aria-expanded={open} onclick={() => toggleError(f.id)} title={open ? t('Show less') : t('Show the whole error')}>{coreText(f.error)}</button>
									{:else if lastEnd(f, now)}<div class="ended">{lastEnd(f, now)}</div>{/if}
								</td>
								<td class="muted">{f.context}</td>
								<td class="numeric" title={t('Open now / since the start')}>{f.connections} <span class="muted">/ {f.totalConnections}</span></td>
								<td class="muted traffic" title={trafficText(f)}>{trafficShort(f)}</td>
								<td class="muted">{age(f.started, now)}</td>
								<td>
									<div class="buttons">
										<button
											class="btn small star"
											class:on={favorite}
											aria-pressed={favorite}
											onclick={() => app.favorites.toggle(f)}
											title={favorite ? t('A favorite: start it again with one click from the sidebar (s)') : t('Keep as a favorite to start with one click (s)')}
										>
											{favorite ? '★' : '☆'} {t('Favorite')}
										</button>
										{#if !toPod(f)}<button class="btn small" onclick={() => reconnect(f)} title={t('Move to the newest ready pod now (r)')}>{t('Reconnect')}</button>{/if}
										<button class="btn small" onclick={() => (app.dialog = { kind: 'benchmark', forward: f })} title={t('HTTP benchmark (b)')}>{t('Benchmark')}</button>
										<button class="btn small danger" onclick={() => stopPortForward(f.id)} title={t('Stop (Ctrl+D)')}>{t('Stop')}</button>
									</div>
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			{:else}
				<div class="empty" role="status">
					{#if app.forwards.length}
						<p>{t('No running port-forward matches the filter.')}</p>
					{:else}
						<p>{t('No port-forwards running.')}</p>
						<p class="muted"><Phrase text={t('Select a pod, deployment or service and press {key} to start one.')} kbd={{ key: 'Shift+F' }} /></p>
					{/if}
					{#if canStart}<button class="btn" onclick={choose} title={t('Choose a namespace, a target and a port (Shift+F)')}>{t('Start a port-forward…')}</button>{/if}
				</div>
			{/if}
			{#if canStart && app.favorites.suggestions.length}
				<div class="suggest" role="status">
					<span>{t('Workloads in this cluster ask for port-forwards in their k9scli.io/port-forwards annotation.')}</span>
					<button class="btn" onclick={() => (app.dialog = { kind: 'addFavorites', entries: app.favorites.suggestions })}>
						{plural(app.favorites.suggestions.length, 'Import {n} forward suggested by the cluster', 'Import {n} forwards suggested by the cluster')}
					</button>
					<button class="btn" onclick={() => app.favorites.dismissSuggestions()}>{t('Not now')}</button>
				</div>
			{/if}
			{#if app.favorites.here.length}
				<div class="favorites" bind:this={list}>
					<datalist id="kubri-stacks">
						{#each stacks as stack (stack)}<option value={stack}></option>{/each}
					</datalist>
					<div class="group-head">
						<h3>{t('Favorites in {context}', { context: app.cluster ? app.prefs.contextName(app.cluster.context) : '' })}</h3>
						{@render groupTools(app.favorites.here, null)}
					</div>
					{#if shared.size}
						<p class="warn" role="status">
							{t('Some favorites share a local port, so only one of them can run at a time: {ports}', { ports: [...shared].join(', ') })}
						</p>
					{/if}
					{#if !favorites.length}
						<p class="muted">{t('No favorite matches the filter.')}</p>
					{/if}
					{#each groups as group (group.key)}
						{@const folds = isFolded(group)}
						{#if groups.length > 1 || group.stack}
							<div class="group-head">
								{#if renamingStack !== null && renamingStack === group.stack}
									<input
										class="rename"
										value={group.stack}
										maxlength="60"
										aria-label={t('Name of this group')}
										title={t('Enter saves, Esc cancels. Leave it empty to take its favorites out of the group.')}
										{@attach selectAll}
										onkeydown={(e) => {
											if (e.key === 'Enter' || e.key === 'Escape') {
												e.preventDefault();
												e.stopPropagation();
												void endStackRename(group.stack ?? '', e.currentTarget, e.key === 'Enter');
											}
										}}
										onblur={(e) => endStackRename(group.stack ?? '', e.currentTarget, true)}
									/>
								{:else}
									<h4 class:mono={!group.stack}>
										<button class="fold" data-group={group.key} aria-expanded={!folds} onclick={() => toggleFold(group)}>
											<span class="chevron" class:opened={!folds} aria-hidden="true">▾</span>
											{group.stack ?? (group.namespace || t('No namespace'))}
										</button>
									</h4>
								{/if}
								{@render groupTools(group.favorites, group)}
							</div>
						{/if}
						{#if !folds}
							<ul>
								{#each group.favorites as f (favoriteKey(f))}
									{@render favoriteRow(f)}
								{/each}
							</ul>
						{/if}
					{/each}
				</div>
			{/if}
		</div>
	</div>
</section>

{#snippet favoriteRow(f: FavoriteForward)}
	{@const on = !!app.favorites.running(f)}
	{@const busy = app.favorites.switching.includes(f)}
	{@const running = app.favorites.running(f)}
	{@const link = running && forwardLink(running)}
	<li class:on>
		<span class="dot" title={on ? t('Running') : t('Stopped')}></span>
		<div class="what">
			<div class="name">
				{#if renaming === favoriteKey(f)}
					<input
						class="rename"
						value={f.name}
						placeholder={f.target.name}
						maxlength="60"
						aria-label={t('Name of this favorite')}
						title={t('Enter saves, Esc cancels. Leave it empty to show the target.')}
						{@attach selectAll}
						onkeydown={(e) => {
							if (e.key === 'Enter' || e.key === 'Escape') {
								e.preventDefault();
								e.stopPropagation();
								void endRename(f, e.currentTarget, e.key === 'Enter');
							}
						}}
						onblur={(e) => endRename(f, e.currentTarget, true)}
					/>
				{:else}
					<strong>{f.name || f.target.name}</strong>
				{/if}
				<span class="muted">{f.name ? `${f.target.resource.plural}/${f.target.name}` : f.target.resource.plural}{f.target.namespace ? ` · ${f.target.namespace}` : ''}</span>
			</div>
			<div class="mono route">
				{#if link?.web}
					<a href={link.url} target="_blank" rel="noreferrer" title={t('Open in the browser (o)')}>{f.address || '127.0.0.1'}:{f.localPort}</a>
				{:else}
					{f.address || '127.0.0.1'}:{f.localPort}
				{/if}
				<span class="muted">→ {f.remotePort}</span>
			</div>
			{#if shared.has(f.localPort)}
				<small class="warn">{t('Another favorite uses local port {port} too', { port: f.localPort })}</small>
			{/if}
		</div>
		<span class="buttons">
			<label class="check" title={t('Start it whenever Kubri connects to this context')}>
				<input type="checkbox" checked={f.startOnConnect} onchange={(e) => app.favorites.setStartOnConnect(f, e.currentTarget.checked)} />
				{t('Start on connect')}
			</label>
			{#if running}
				<button class="btn" onclick={() => openForward(running)}>{link?.web ? t('Open') : t('Copy address')}</button>
			{/if}
			<button class="btn" class:danger={on} onclick={() => app.favorites.switch(f)} disabled={busy}>
				{busy ? (on ? t('Stopping…') : t('Starting…')) : on ? t('Stop') : t('Start')}
			</button>
			<button class="btn" onclick={() => (app.dialog = { kind: 'newForward', favorite: f })} disabled={!canStart || busy} title={t('Change its target, ports, address or name')}>{t('Edit…')}</button>
			<button class="btn" data-rename={favoriteKey(f)} onclick={() => startRename(f)} disabled={renaming === favoriteKey(f)} title={t('Give it a name to show instead of the target')}>{t('Rename')}</button>
			<button
				class="btn"
				data-stack={favoriteKey(f)}
				onclick={() => (editing = favoriteKey(f))}
				disabled={editing === favoriteKey(f)}
				title={t('Put it in a group to start and share with others, and name its environment variables')}
			>{t('Group…')}</button>
			<button class="btn" onclick={() => app.favorites.remove(f)} title={t('Forget this favorite')}>{t('Remove')}</button>
		</span>
		{#if editing === favoriteKey(f)}
			<form
				class="details"
				onsubmit={(e) => {
					e.preventDefault();
					void endEdit(f, e.currentTarget, true);
				}}
			>
				<label class="field">
					{t('Group')}
					<input name="group" value={f.group ?? ''} list="kubri-stacks" maxlength="60" placeholder={t('None')} onkeydown={(e) => cancelEdit(e, f)} {@attach selectAll} />
				</label>
				<label class="field">
					{t('Variable name')}
					<input name="env" class="mono" value={f.env ?? ''} maxlength="60" placeholder={envName(f.target.name)} spellcheck="false" onkeydown={(e) => cancelEdit(e, f)} />
				</label>
				<button class="btn" type="submit">{t('Save')}</button>
				<button
					class="btn"
					type="button"
					onclick={(e) => {
						if (e.currentTarget.form) void endEdit(f, e.currentTarget.form, false);
					}}>{t('Cancel')}</button
				>
			</form>
		{/if}
	</li>
{/snippet}

{#snippet groupTools(favorites: FavoriteForward[], group: FavoriteGroup | null)}
	{@const on = favorites.filter((f) => !!app.favorites.running(f)).length}
	{@const starting = favorites.filter((f) => f.startOnConnect).length}
	{@const name = group ? (group.stack ?? group.namespace) : null}
	<span class="group-buttons">
		{#if favorites.length > 1}
			<span class="muted count">{t('{on} of {n} running', { on, n: favorites.length })}</span>
			<label class="check" title={t('Start them whenever Kubri connects to this context')}>
				<input
					type="checkbox"
					checked={starting === favorites.length}
					indeterminate={starting > 0 && starting < favorites.length}
					onchange={(e) => app.favorites.setStartOnConnectAll(favorites, e.currentTarget.checked)}
					aria-label={name ? t('Start all in {namespace} on connect', { namespace: name }) : undefined}
				/>
				{t('Start on connect')}
			</label>
			<button class="btn small" onclick={() => app.favorites.switchAll(favorites, true)} disabled={on === favorites.length} aria-label={name ? t('Start all in {namespace}', { namespace: name }) : undefined}>{t('Start all')}</button>
			<button class="btn small" onclick={() => app.favorites.switchAll(favorites, false)} disabled={on === 0} aria-label={name ? t('Stop all in {namespace}', { namespace: name }) : undefined}>{t('Stop all')}</button>
		{/if}
		<button
			class="btn small"
			aria-haspopup="menu"
			onclick={(e) => groupMenu(e, favorites, group)}
			title={t('Copy to another context, or copy as environment variables')}
			aria-label={name ? t('More for {namespace}', { namespace: name }) : t('More for all favorites')}
		>⋯</button>
	</span>
{/snippet}

<style>
	section {
		display: flex;
		flex-direction: column;
		min-height: 0;
		min-width: 0;
		padding: 0 24px 20px;
	}
	.card {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
		border: 1px solid var(--border);
		border-radius: 10px;
		background: var(--surface-1);
		overflow: hidden;
	}
	.favorites {
		padding: 12px 16px 18px;
		border-top: 1px solid var(--border-subtle);
	}
	.group-head {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: 6px 12px;
		margin: 6px 0 10px;
	}
	.group-head h3 {
		margin: 0;
	}
	.fold {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		padding: 0;
		border: none;
		background: none;
		color: var(--text);
		font: inherit;
	}
	.fold .chevron {
		display: inline-block;
		color: var(--text-muted);
		transform: rotate(-90deg);
		transition: transform 0.12s;
	}
	.fold .chevron.opened {
		transform: none;
	}
	.group-head > .rename {
		margin-top: 8px;
		width: min(260px, 100%);
		padding: 3px 8px;
		font-size: 13px;
		font-weight: 600;
	}
	.filter {
		width: min(240px, 100%);
	}
	.filter :global(.search) {
		height: 32px;
	}
	.suggest {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px 12px;
		padding: 12px 16px;
		border-top: 1px solid var(--border-subtle);
		background: color-mix(in srgb, var(--accent) 6%, var(--surface-1));
		font-size: 13px;
	}
	.suggest span {
		flex: 1 1 260px;
	}
	.warn {
		color: var(--warn);
	}
	p.warn {
		margin: 0 0 10px;
		font-size: 13px;
	}
	.what small.warn {
		font-size: 12px;
	}
	.details {
		display: flex;
		flex-wrap: wrap;
		align-items: end;
		gap: 8px 10px;
		flex-basis: 100%;
	}
	.details .field {
		display: grid;
		gap: 4px;
		flex: 1 1 180px;
		color: var(--text-muted);
		font-size: 12px;
	}
	.details input {
		padding: 4px 8px;
		font-size: 13px;
		color: var(--text);
	}
	.group-head h4 {
		margin: 8px 0 0;
		font-size: 13px;
		font-weight: 600;
	}
	.favorites ul + .group-head {
		margin-top: 18px;
	}
	.group-buttons {
		display: inline-flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
	}
	.group-buttons .count {
		font-size: 12px;
	}
	.favorites h3 {
		margin: 6px 0 10px;
		font-size: 11px;
		font-weight: 600;
		letter-spacing: 0.06em;
		text-transform: uppercase;
		color: var(--text-muted);
	}
	.favorites ul {
		display: grid;
		gap: 8px;
		margin: 0;
		padding: 0;
		list-style: none;
		font-size: 14px;
	}
	.favorites li {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 10px 14px;
		padding: 12px 14px;
		border: 1px solid var(--border-subtle);
		border-radius: 8px;
		background: var(--surface-1);
	}
	.favorites li.on {
		border-color: color-mix(in srgb, var(--ok) 35%, var(--border-subtle));
		background: color-mix(in srgb, var(--ok) 5%, var(--surface-1));
	}
	.favorites .what {
		display: grid;
		gap: 3px;
		min-width: 0;
	}
	.favorites .name {
		display: flex;
		flex-wrap: wrap;
		align-items: baseline;
		gap: 8px;
		min-width: 0;
	}
	.favorites .name strong {
		font-size: 15px;
		font-weight: 600;
	}
	.favorites .name .muted {
		font-size: 12.5px;
		white-space: nowrap;
	}
	.favorites .rename {
		width: min(260px, 100%);
		padding: 3px 8px;
		font-size: 15px;
		font-weight: 600;
	}
	.kept-name {
		margin-bottom: 2px;
		font-family: var(--sans);
		font-size: 13px;
		font-weight: 600;
	}
	.favorites .route {
		font-size: 13px;
	}
	.favorites .buttons {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		margin-left: auto;
	}
	.favorites .dot {
		flex: none;
		width: 10px;
		height: 10px;
		border: 2px solid var(--text-muted);
		border-radius: 50%;
	}
	.favorites li.on .dot {
		border-color: var(--ok);
		background: var(--ok);
	}
	.check {
		display: flex;
		align-items: center;
		gap: 6px;
		color: var(--text-muted);
		font-size: 12px;
		white-space: nowrap;
	}
	.star.on {
		color: var(--accent-strong);
	}
	.table-wrap {
		flex: 1;
		min-height: 0;
		overflow: auto;
	}
	table {
		width: 100%;
		border-collapse: collapse;
		font-size: 14px;
	}
	th {
		position: sticky;
		top: 0;
		z-index: 1;
		padding: 11px 12px;
		background: var(--surface-1);
		border-bottom: 1px solid var(--border);
		text-align: left;
		font-size: 12px;
		font-weight: 600;
		color: var(--text-muted);
		white-space: nowrap;
	}
	th:first-child,
	td:first-child {
		padding-left: 16px;
	}
	td {
		padding: 15px 12px;
		border-bottom: 1px solid var(--border-subtle);
		white-space: nowrap;
		vertical-align: middle;
	}
	tbody tr:hover {
		background: color-mix(in srgb, var(--surface-2) 55%, transparent);
	}
	tbody tr.cursor {
		background: color-mix(in srgb, var(--accent) 10%, var(--surface-1));
		box-shadow: inset 3px 0 0 var(--accent);
	}
	.mono {
		font-family: var(--mono);
		font-size: 13px;
	}
	a {
		color: var(--accent-strong);
	}
	.link {
		margin-left: 6px;
		padding: 0;
		border: none;
		background: none;
		color: var(--text-muted);
		font-size: 11px;
		text-decoration: underline;
	}
	.ended {
		color: var(--text-muted);
		font-family: var(--sans);
		font-size: 11.5px;
	}
	.error {
		display: block;
		max-width: 360px;
		padding: 0;
		border: none;
		background: none;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		text-align: left;
		color: var(--bad);
		font: inherit;
		font-size: 11.5px;
		cursor: pointer;
	}
	.error.open {
		max-width: 480px;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.goto {
		padding: 0;
		border: none;
		background: none;
		color: inherit;
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.goto:hover,
	.goto:focus-visible {
		color: var(--accent-strong);
		text-decoration: underline;
	}
	.ready {
		display: inline-block;
		width: 7px;
		height: 7px;
		margin-right: 6px;
		border-radius: 50%;
		background: var(--ok);
		vertical-align: middle;
	}
	.ready.off {
		background: var(--warn);
	}
	.not-ready,
	.waiting {
		color: var(--warn);
		font-family: var(--sans);
		font-size: 12px;
	}
	.not-ready {
		margin-left: 6px;
	}
	.traffic {
		font-size: 12px;
		font-variant-numeric: tabular-nums;
	}
	.numeric {
		text-align: right;
		font-variant-numeric: tabular-nums;
	}
	.muted {
		color: var(--text-muted);
	}
	.buttons {
		display: flex;
		gap: 6px;
		justify-content: flex-end;
	}
	.empty {
		padding: 40px 24px;
		text-align: center;
	}
	.empty p {
		margin: 4px 0;
	}
	.empty :global(kbd) {
		padding: 0 5px;
		border: 1px solid var(--border);
		border-radius: 4px;
		background: var(--surface-2);
		font-family: var(--mono);
		font-size: 11px;
	}
	@media (max-width: 720px) {
		section {
			padding: 0 12px 12px;
		}
	}
</style>
