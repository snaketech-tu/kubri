<script lang="ts">
	import { t } from '../i18n';
	import { forControl } from '../keys';
	import { follow } from '../roving';
	import { tick } from 'svelte';
	import { reconnectPortForward, saveFile, stopPortForward, stopPortForwards } from '../actions';
	import { backend, type FavoriteForward, type PortForwardInfo } from '../api';
	import { age, errorMessage } from '../format';
	import { exportFavorites as favoritesFile } from '../forward-import';
	import { lastEnd, movedFrom, toPod, trafficShort, trafficText } from '../forwards';
	import { app, byNamespace, favoriteKey } from '../state.svelte';
	import PageHeader from './PageHeader.svelte';
	import Phrase from './Phrase.svelte';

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

	const forwards = $derived(app.forwards);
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

	function url(f: PortForwardInfo) {
		// Listening on every address: in the browser, the server's own name reaches it.
		const everywhere = f.address === '0.0.0.0' || f.address === '::';
		const host = everywhere ? (backend.desktop ? 'localhost' : location.hostname) : f.address;
		return `http://${host.includes(':') && !host.startsWith('[') ? `[${host}]` : host}:${f.localPort}`;
	}

	function open(f: PortForwardInfo) {
		backend.openUrl(url(f)).catch((err: unknown) => app.toast(errorMessage(err), 'bad'));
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

	/** Favorites by namespace; one group is shown without a heading. */
	const groups = $derived(byNamespace(app.favorites.here));

	function addFavorites() {
		if (canStart) app.dialog = { kind: 'addFavorites' };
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

	function copy(f: PortForwardInfo) {
		void navigator.clipboard.writeText(url(f)).then(() => app.toast(t('Copied {url}', { url: url(f) })));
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
					if (current) copy(current);
					return true;
				case 'o':
					if (current) open(current);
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
			{#if canStart && app.favorites.here.length}<button class="btn" onclick={exportFavorites} title={t('Save the favorites of this context as a file to share')}>{t('Export favorites')}</button>{/if}
			{#if canStart}<button class="btn" onclick={addFavorites} title={t('From kubectl commands, a file or every Service of a namespace')}>{t('Add favorites…')}</button>{/if}
			{#if canStart && forwards.length}<button class="btn" onclick={choose} title={t('Choose a namespace, a target and a port (Shift+F)')}>{t('Start a port-forward…')}</button>{/if}
			{#if forwards.length > 1}<button class="btn danger" onclick={() => stopPortForwards(forwards.map((f) => f.id))} title={t('Stop every running port-forward, of every context')}>{t('Stop all')}</button>{/if}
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
							<tr class:cursor={i === cursor} onclick={() => (cursorId = f.id)} onfocusin={() => (cursorId = f.id)}>
								<td class="mono">
									<a href={url(f)} target="_blank" rel="noreferrer" title={t('Open in the browser (o)')}>{f.address}:{f.localPort}</a>
									<button class="link" onclick={() => copy(f)} title={t('Copy URL (c)')}>{t('copy')}</button>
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
										<button class="error" class:open aria-expanded={open} onclick={() => toggleError(f.id)} title={open ? t('Show less') : t('Show the whole error')}>{f.error}</button>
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
					<p>{t('No port-forwards running.')}</p>
					<p class="muted"><Phrase text={t('Select a pod, deployment or service and press {key} to start one.')} kbd={{ key: 'Shift+F' }} /></p>
					{#if canStart}<button class="btn" onclick={choose} title={t('Choose a namespace, a target and a port (Shift+F)')}>{t('Start a port-forward…')}</button>{/if}
				</div>
			{/if}
			{#if app.favorites.here.length}
				<div class="favorites" bind:this={list}>
					<div class="group-head">
						<h3>{t('Favorites in {context}', { context: app.cluster ? app.prefs.contextName(app.cluster.context) : '' })}</h3>
						{@render switchAll(app.favorites.here, null)}
					</div>
					{#each groups as group (group.namespace)}
					{#if groups.length > 1}
						<div class="group-head">
							<h4 class="mono">{group.namespace || t('No namespace')}</h4>
							{@render switchAll(group.favorites, group.namespace)}
						</div>
					{/if}
					<ul>
						{#each group.favorites as f (favoriteKey(f))}
							{@const on = !!app.favorites.running(f)}
							{@const busy = app.favorites.switching.includes(f)}
							{@const running = app.favorites.running(f)}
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
										{#if running}
											<a href={url(running)} target="_blank" rel="noreferrer" title={t('Open in the browser (o)')}>{f.address || '127.0.0.1'}:{f.localPort}</a>
										{:else}
											{f.address || '127.0.0.1'}:{f.localPort}
										{/if}
										<span class="muted">→ {f.remotePort}</span>
									</div>
								</div>
								<span class="buttons">
									<label class="check" title={t('Start it whenever Kubri connects to this context')}>
										<input type="checkbox" checked={f.startOnConnect} onchange={(e) => app.favorites.setStartOnConnect(f, e.currentTarget.checked)} />
										{t('Start on connect')}
									</label>
									{#if running}
										<button class="btn" onclick={() => open(running)}>{t('Open')}</button>
									{/if}
									<button class="btn" class:danger={on} onclick={() => app.favorites.switch(f)} disabled={busy}>
										{busy ? (on ? t('Stopping…') : t('Starting…')) : on ? t('Stop') : t('Start')}
									</button>
									<button class="btn" onclick={() => (app.dialog = { kind: 'newForward', favorite: f })} disabled={!canStart || busy} title={t('Change its target, ports, address or name')}>{t('Edit…')}</button>
									<button class="btn" data-rename={favoriteKey(f)} onclick={() => startRename(f)} disabled={renaming === favoriteKey(f)} title={t('Give it a name to show instead of the target')}>{t('Rename')}</button>
									<button class="btn" onclick={() => app.favorites.remove(f)} title={t('Forget this favorite')}>{t('Remove')}</button>
								</span>
							</li>
						{/each}
					</ul>
					{/each}
				</div>
			{/if}
		</div>
	</div>
</section>

{#snippet switchAll(favorites: FavoriteForward[], namespace: string | null)}
	{@const on = favorites.filter((f) => !!app.favorites.running(f)).length}
	{#if favorites.length > 1}
		<span class="group-buttons">
			<span class="muted count">{t('{on} of {n} running', { on, n: favorites.length })}</span>
			<button class="btn small" onclick={() => app.favorites.switchAll(favorites, true)} disabled={on === favorites.length} aria-label={namespace ? t('Start all in {namespace}', { namespace }) : undefined}>{t('Start all')}</button>
			<button class="btn small" onclick={() => app.favorites.switchAll(favorites, false)} disabled={on === 0} aria-label={namespace ? t('Stop all in {namespace}', { namespace }) : undefined}>{t('Stop all')}</button>
		</span>
	{/if}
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
