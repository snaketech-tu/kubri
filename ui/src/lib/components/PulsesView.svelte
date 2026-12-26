<script module lang="ts">
	import type { Sample } from '../pulse';

	/** Trend lines survive leaving the page, per context and namespace. */
	const kept = new Map<string, { cpu: Sample[]; memory: Sample[] }>();
</script>

<script lang="ts">
	import { forControl, reachedByKeys } from '../keys';
	import { tick } from 'svelte';
	import { backend, type CertificateAlert, type Consumer, type KindPulse, type ObjectRef, type Pulse, type RecentEvent, type ResourceRef, type WaitingPod } from '../api';
	import { age, cpuText, errorMessage, memoryText as memory, relative } from '../format';
	import { fleetState, serverHost, workloads } from '../fleet';
	import { attentionItems, crowded, kindLabel, namespacePart, record, splitKinds, trendValue, troubled } from '../pulse';
	import { app, findResource } from '../state.svelte';
	import { plural, t } from '../i18n';
	import Crumbs from './Crumbs.svelte';
	import { nearestVertically } from '../roving';
	import { every } from '../poll';
	import HealthIcon from './HealthIcon.svelte';
	import OtherContexts from './OtherContexts.svelte';
	import OverviewAttention from './OverviewAttention.svelte';
	import OverviewCount from './OverviewCount.svelte';
	import OverviewTrend from './OverviewTrend.svelte';
	import OverviewUsage from './OverviewUsage.svelte';
	import Icon, { type IconName } from './Icon.svelte';
	import ToolLinks from './ToolLinks.svelte';

	const REFRESH_MS = 30_000;
	/** Recent warnings the overview lists; the events list has them all. */
	const RECENT = 6;

	let pulse = $state<Pulse | null>(null);
	let error = $state<string | null>(null);
	let refreshing = $state(false);
	/** Loads the overview again now, without waiting for the next refresh. */
	let refreshNow = async () => {};
	let updated = $state(0);
	let now = $state(Date.now());
	let cpuHistory = $state.raw<Sample[]>([]);
	let memoryHistory = $state.raw<Sample[]>([]);
	/** The last hour from Prometheus, when it is there; live samples continue it. */
	let stored = $state.raw<{ cpu: Sample[]; memory: Sample[] } | null>(null);
	let cursor = $state(0);
	/** The cursor shows once the keys move it, not on a mouse user's first look. */
	let keyboard = $state(false);
	/** Whether the focus is on something other than a tile, such as a link reached with Tab. */
	let away = $state(false);
	/** The one tile marked for the keys: the arrows and Tab move the same mark. */
	const marked = (index: number) => keyboard && !away && cursor === index;
	let body = $state<HTMLDivElement>();

	const namespace = $derived(app.namespace || null);
	const HOUR = 3600_000;
	/** Prometheus' history, then the samples taken since. */
	const joined = (history: Sample[], live: Sample[]) => {
		const last = history[history.length - 1]?.at ?? 0;
		return [...history, ...live.filter((s) => s.at > last)];
	};
	const cpuTrend = $derived(stored?.cpu.length ? joined(stored.cpu, cpuHistory) : cpuHistory);
	const memoryTrend = $derived(stored?.memory.length ? joined(stored.memory, memoryHistory) : memoryHistory);
	const trendWindow = $derived(stored?.cpu.length ? HOUR : undefined);

	$effect(() => {
		const ns = namespace;
		const key = `${app.cluster?.context}/${ns}`;
		let cancelled = false;
		/** The load under way: a refresh asked for meanwhile waits for it instead of starting another. */
		let loading: Promise<void> | null = null;
		pulse = null;
		error = null;
		cpuHistory = record(kept.get(key)?.cpu ?? [], null, Date.now());
		memoryHistory = record(kept.get(key)?.memory ?? [], null, Date.now());
		const fetchPulse = async () => {
			try {
				const next = await backend.call('pulse', { namespace: ns });
				if (cancelled) return;
				const at = Date.now();
				pulse = next;
				error = null;
				updated = at;
				cpuHistory = record(cpuHistory, trendValue(next.cpu), at);
				memoryHistory = record(memoryHistory, trendValue(next.memory), at);
				kept.set(key, { cpu: cpuHistory, memory: memoryHistory });
			} catch (err) {
				if (!cancelled) error = errorMessage(err);
			}
		};
		const load = () => (loading ??= fetchPulse().finally(() => (loading = null)));
		const loadHistory = async () => {
			if (!app.integrations.has('prometheus')) return;
			try {
				const history = await backend.call('usageHistory', { namespace: ns, seconds: HOUR / 1000 });
				if (cancelled) return;
				const samples = (id: string) =>
					(history.charts.find((c) => c.id === id)?.series[0]?.points ?? []).map(([at, value]) => ({ at: at * 1000, value }));
				stored = { cpu: samples('cpu'), memory: samples('memory') };
			} catch {
				stored = null;
			}
		};
		stored = null;
		refreshNow = async () => {
			refreshing = true;
			await load();
			refreshing = false;
		};
		void load();
		void loadHistory();
		const stopRefresh = every(REFRESH_MS, load);
		const stopHistory = every(60_000, loadHistory);
		const clock = setInterval(() => (now = Date.now()), 1000);
		return () => {
			cancelled = true;
			stopRefresh();
			stopHistory();
			clearInterval(clock);
		};
	});

	const PODS: ResourceRef = { group: '', version: 'v1', plural: 'pods' };

	/**
	 * Opens a list, in `namespace` when given; with `problems`, only the rows that need a look,
	 * since those are why it was opened.
	 */
	function openList(ref: ResourceRef, problems = false, namespace?: string) {
		const resource = findResource(app.resources, ref);
		if (!resource) {
			app.toast(t('{plural} is not served by this cluster', { plural: ref.plural }), 'bad');
			return;
		}
		app.open(resource, namespace);
		if (problems && app.page === 'resources') app.attentionRequest = true;
	}

	function openKind(kind: KindPulse | null | undefined, fallback: ResourceRef) {
		openList(kind?.resource ?? fallback, troubled(kind));
	}

	function openObject(object: ObjectRef) {
		const resource = findResource(app.resources, object.resource);
		if (resource) app.showDetails(resource, { ...object, context: app.cluster?.context });
		else app.toast(t('{kind} {name} cannot be opened here', { kind: object.resource.plural, name: object.name }), 'bad');
	}

	/**
	 * One pod that cannot start opens itself; several open the pods that need a look, where they
	 * are: they are counted in all namespaces, whichever is selected.
	 */
	function openWaiting(waiting: WaitingPod[]) {
		if (waiting.length === 1) {
			openObject(waiting[0].object);
			return;
		}
		const places = new Set(waiting.map((w) => w.object.namespace ?? ''));
		const [only] = places;
		openList(PODS, true, places.size === 1 && only ? only : 'all');
	}

	/** A pod opens itself; a namespace opens its pods. */
	function openConsumer(consumer: Consumer) {
		const resource = findResource(app.resources, PODS);
		if (consumer.object.resource.plural !== 'namespaces') openObject(consumer.object);
		else if (resource) app.open(resource, consumer.object.name);
	}

	const pods = $derived(pulse?.kinds.find((k) => k.kind === 'Pod'));
	const nodes = $derived(pulse?.kinds.find((k) => k.kind === 'Node'));
	const work = $derived(pulse ? workloads(pulse.kinds) : null);
	/** The same line the cluster's card on the Clusters page shows. */
	const health = $derived(
		pulse && app.cluster ? fleetState({ ...app.cluster, error: null, millis: 0, kinds: pulse.kinds, cpu: null, memory: null }) : null
	);
	const usageList: ResourceRef = $derived(
		namespace ? { group: '', version: 'v1', plural: 'pods' } : { group: '', version: 'v1', plural: 'nodes' }
	);

	const kindGroups = $derived(splitKinds(pulse?.kinds ?? []));
	let showHealthy = $state(false);
	let showRecent = $state(false);
	const shownKinds = $derived(showHealthy ? [...kindGroups.problems, ...kindGroups.healthy] : kindGroups.problems);

	/** What arrow keys move between and Enter opens: the cards on top, then the kinds. */
	const tiles = $derived<(() => void)[]>([
		() => openKind(pods, PODS),
		() => openKind(nodes, { group: '', version: 'v1', plural: 'nodes' }),
		() => openKind(work, { group: 'apps', version: 'v1', plural: 'deployments' }),
		() => openList(usageList),
		() => openList(usageList),
		...shownKinds.map((k) => () => openList(k.resource, troubled(k)))
	]);
	const KIND_TILES = 5;

	const attention = $derived(attentionItems(pulse?.attention ?? []));

	/** What uses the most of a resource that is close to full. */
	const busy = $derived(
		pulse
			? [
					{ id: 'cpu', label: t('CPU'), consumers: pulse.top.cpu, format: cores, show: crowded(pulse.cpu) },
					{ id: 'memory', label: t('Memory'), consumers: pulse.top.memory, format: memory, show: crowded(pulse.memory) }
				].filter((b) => b.show && b.consumers.length)
			: []
	);
	const scopeText = $derived(namespace ? t('Namespace {name}', { name: namespace }) : t('All namespaces'));
	const clusterText = $derived(
		app.cluster ? [serverHost(app.cluster.server), app.cluster.version].filter(Boolean).join(' · ') : ''
	);

	function openCertificate(alert: CertificateAlert) {
		const resource = findResource(app.resources, alert.object.resource);
		if (resource) app.showDetails(resource, { ...alert.object, context: app.cluster?.context });
	}

	function openEvent(event: RecentEvent) {
		const resource = findResource(app.resources, event.object.resource);
		if (resource) app.showDetails(resource, { ...event.object, resource });
		else app.toast(t('{kind} {name} cannot be opened here', { kind: event.objectKind, name: event.object.name }), 'bad');
	}

	/** CPU in cores, or in millicores for those who chose kubectl's units. */
	function cores(millicores: number) {
		return cpuText(millicores, true);
	}

	const KIND_ICONS: Record<string, IconName> = {
		Pod: 'pod',
		Deployment: 'deployment',
		StatefulSet: 'statefulset',
		DaemonSet: 'daemonset',
		Job: 'job',
		CronJob: 'cronjob',
		Node: 'node',
		PersistentVolumeClaim: 'volume',
		PersistentVolume: 'volume',
		Certificate: 'lock'
	};

	function activate(index: number) {
		cursor = index;
		tiles[index]?.();
	}

	function move(delta: number) {
		keyboard = true;
		cursor = Math.max(0, Math.min(tiles.length - 1, cursor + delta));
		void tick().then(() => body?.querySelector<HTMLElement>(`[data-tile="${cursor}"]`)?.focus());
	}

	/** Down or up to the nearest tile in the next row, as the tiles sit on the page. */
	function moveVertically(down: boolean) {
		const boxes = tiles.map((_, i) => {
			const r = body?.querySelector<HTMLElement>(`[data-tile="${i}"]`)?.getBoundingClientRect();
			return r ? { left: r.left, top: r.top, width: r.width, height: r.height } : { left: 0, top: 0, width: 0, height: 0 };
		});
		// The first key shows where the cursor is; at an edge it stays.
		const next = marked(cursor) ? nearestVertically(boxes, cursor, down) : null;
		move(next === null ? 0 : next - cursor);
	}

	/** Tab moves the cursor too: to the tile it reaches, or off the tiles while it is elsewhere. */
	function onfocusin(e: FocusEvent) {
		const tile = (e.target as HTMLElement).closest?.<HTMLElement>('[data-tile]');
		if (tile && body?.contains(tile)) {
			cursor = Number(tile.dataset.tile);
			if (reachedByKeys(tile)) keyboard = true;
			away = false;
		} else away = e.target !== document.body;
	}

	function onfocusout(e: FocusEvent) {
		// Nothing has the focus now, so the arrows start from the cursor again.
		if (!e.relatedTarget) away = false;
	}

	function onkeydown(e: KeyboardEvent) {
		if (app.overlayOpen || e.ctrlKey || e.metaKey || e.altKey) return;
		if (forControl(e)) return;
		const handled = (() => {
			switch (e.key) {
				case 'ArrowRight':
				case 'l':
					move(1);
					return true;
				case 'ArrowLeft':
				case 'h':
					move(-1);
					return true;
				case 'ArrowDown':
				case 'j':
					moveVertically(true);
					return true;
				case 'ArrowUp':
				case 'k':
					moveVertically(false);
					return true;
				case 'Enter':
					tiles[cursor]?.();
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

<svelte:window {onkeydown} {onfocusin} {onfocusout} />

<section>
	<header>
		<Crumbs crumbs={[t('Overview')]} />
		<div class="heading">
			<div>
				<h1>{t('Overview')}</h1>
				<p class="subtitle">
					{scopeText}{app.environment ? ` · ${app.environment}` : ''}
					{#if clusterText}<span class="mono">· {clusterText}</span>{/if}
				</p>
			</div>
			<div class="state">
				<ToolLinks {namespace} />
				<!-- One line: the cards below count pods and workloads, so it says what needs a look. -->
				{#if attention.length}
					<span class="tag warn" role="status"><Icon name="warning" size={14} />{plural(attention.length, '{n} needs attention', '{n} need attention')}</span>
				{:else if health?.health}
					<span class="health" role="status"><HealthIcon health={health.health} size={11} />{health.summary}</span>
				{:else if health?.limited}
					<span class="health" role="status"><Icon name="lock" size={12} />{health.summary}</span>
				{/if}
				{#if updated}
					<span class="live" title={t('Refreshes every {seconds} seconds', { seconds: REFRESH_MS / 1000 })}>
						<span class="dot"></span>{t('Updated {age} ago', { age: age(new Date(updated).toISOString(), now) || '0s' })}
					</span>
				{/if}
				{#if updated || error}
					<button class="link" onclick={() => void refreshNow()} disabled={refreshing}>
						{refreshing ? t('Refreshing…') : t('Refresh')}
					</button>
				{/if}
			</div>
		</div>
	</header>

	{#if error}
		<div class="error" role="alert">
			{t('Could not load the overview: {error}', { error })}{pulse ? ` ${t('Showing the last values.')}` : ''}
		</div>
	{/if}

	{#if pulse}
		<div class="body" bind:this={body}>
			<div class="kpis">
				<div class="kpi-cell">
					<OverviewCount label={t('Healthy pods')} icon="pod" kind={pods} scope={namespace ? t('In {namespace}', { namespace }) : t('All namespaces')} index={0} marked={marked(0)} onopen={() => activate(0)} />
				</div>
				<div class="kpi-cell">
					<OverviewCount label={t('Ready nodes')} icon="node" kind={nodes} scope={t('Cluster-wide')} index={1} marked={marked(1)} onopen={() => activate(1)} />
				</div>
				<div class="kpi-cell">
					<OverviewCount label={t('Ready workloads')} icon="deployment" kind={work} scope={namespace ? t('In {namespace}', { namespace }) : t('All namespaces')} index={2} marked={marked(2)} onopen={() => activate(2)} />
				</div>
				<div class="kpi-cell">
					<OverviewUsage
						label={t('CPU')}
						resource="cpu"
						usage={pulse.cpu}
						waiting={pulse.waiting}
						format={cores}
						index={3}
						marked={marked(3)}
						onopen={() => activate(3)}
						onwaiting={openWaiting}
					/>
				</div>
				<div class="kpi-cell">
					<OverviewUsage
						label={t('Memory')}
						resource="memory"
						usage={pulse.memory}
						waiting={pulse.waiting}
						format={memory}
						index={4}
						marked={marked(4)}
						onopen={() => activate(4)}
						onwaiting={openWaiting}
					/>
				</div>
			</div>

			<div class="columns">
				<div class="main-column">
					<OverviewAttention
						items={attention}
						eventsError={pulse.events.error}
						{namespace}
						{now}
						onopen={openObject}
						onall={() => openList({ group: '', version: 'v1', plural: 'events' })}
					/>

					{#if pulse.rollouts.length}
						<section class="card" aria-labelledby="rollouts-title">
							<div class="card-head">
								<div>
									<h2 id="rollouts-title">{t('Active rollouts')} <span class="n">{pulse.rollouts.length}</span></h2>
									<p>{t('Workloads on their way to a new version.')}</p>
								</div>
							</div>
							<ul class="events rows">
								{#each pulse.rollouts as rollout (`${rollout.kind}/${rollout.object.namespace}/${rollout.object.name}`)}
									<li>
										<button onclick={() => openObject(rollout.object)} title={t('Open {name}', { name: rollout.object.name })}>
											<span class="what">
												<span class="message"><Icon name={KIND_ICONS[rollout.kind] ?? 'resource'} size={14} /> {rollout.object.name}</span>
												<span class="muted">{rollout.kind}{rollout.object.namespace ? ` · ${rollout.object.namespace}` : ''}</span>
											</span>
											<span class="amount">
												{#if rollout.stuck}<span class="tag bad">{t('Stuck')}</span>{/if}
												{t('{updated} of {desired} updated · {ready} ready', { updated: rollout.updated, desired: rollout.desired, ready: rollout.ready })}
											</span>
										</button>
									</li>
								{/each}
							</ul>
						</section>
					{/if}

					<section class="card" aria-labelledby="events-title">
						<div class="card-head">
							<div>
								<h2 id="events-title">{t('Recent warnings')}</h2>
								<p>{t('{warnings} warnings · {normal} normal, last hour', { warnings: pulse.events.warning, normal: pulse.events.normal })}</p>
							</div>
							{#if pulse.events.recent.length}
								<!-- The same warnings as above, as Kubernetes words them: folded, for those who want them. -->
								<button class="link" aria-expanded={showRecent} onclick={() => (showRecent = !showRecent)}>
									{showRecent ? t('Hide') : t('Show')}
								</button>
							{/if}
						</div>
						{#if pulse.events.recent.length && !showRecent}
							<!-- Folded. -->
						{:else if pulse.events.recent.length}
							<ul class="events">
								{#each pulse.events.recent.slice(0, RECENT) as event, i (i)}
									<li>
										<button onclick={() => openEvent(event)} title={t('Open {name}', { name: event.object.name })}>
											<span class="when">{age(event.lastSeen, now) || t('now')}</span>
											<span class="tag warn">{event.reason}</span>
											<span class="what">
												<span class="message">{event.message}</span>
												<span class="muted"
													>{event.objectKind} / {event.object.name}{event.count > 1 ? ` · ${event.count}×` : ''}</span
												>
											</span>
										</button>
									</li>
								{/each}
							</ul>
						{:else}
							<p class="empty">{t('No warnings in the last hour.')}</p>
						{/if}
					</section>
				</div>

				<div class="side-column">
					{#if busy.length}
						<section class="card" aria-labelledby="top-title">
							<div class="card-head">
								<div>
									<h2 id="top-title">{t('Top consumers')}</h2>
									<p>{namespace ? t('The pods that use or reserve the most.') : t('The namespaces that reserve the most.')}</p>
								</div>
							</div>
							{#each busy as b (b.id)}
								<h3 class="sub">{b.label}</h3>
								<ul class="events rows">
									{#each b.consumers as consumer (`${consumer.object.namespace}/${consumer.object.name}`)}
										<li>
											<button onclick={() => openConsumer(consumer)} title={t('Open {name}', { name: consumer.object.name })}>
												<span class="what"><span class="message">{consumer.object.name}</span></span>
												<span class="amount">
													{consumer.used !== null
														? t('{amount} in use', { amount: b.format(consumer.used) })
														: t('{amount} reserved', { amount: b.format(consumer.requested) })}
												</span>
											</button>
										</li>
									{/each}
								</ul>
							{/each}
						</section>
					{/if}

					<section class="card" aria-labelledby="health-title">
						<div class="card-head">
							<h2 id="health-title">{t('Resource health')}</h2>
						</div>
						<ul class="kinds">
							{#each shownKinds as kind, i (kind.kind)}
								{@render kindRow(kind, i + KIND_TILES)}
							{/each}
							{#if kindGroups.healthy.length}
								<li>
									<button class="fold" aria-expanded={showHealthy} onclick={() => (showHealthy = !showHealthy)}>
										<span class="kind-name">
											<Icon name="ok" />
											{plural(kindGroups.healthy.length, '{n} kind is healthy', '{n} kinds are healthy')}
										</span>
										<span class="muted">{showHealthy ? t('Hide') : t('Show')}</span>
									</button>
								</li>
							{/if}
						</ul>
					</section>

					{#if pulse.certificates.length}
						<section class="card" aria-labelledby="certificates-title">
							<div class="card-head">
								<h2 id="certificates-title">{t('Certificates')} <span class="n">{pulse.certificates.length}</span></h2>
								<button class="link" onclick={() => openList(pulse!.certificates[0].object.resource)}>
									{t('All')} <Icon name="arrow" size={15} />
								</button>
							</div>
							<ul class="events">
								{#each pulse.certificates as alert (`${alert.object.namespace}/${alert.object.name}`)}
									<li>
										<button onclick={() => openCertificate(alert)} title={t('Open {name}', { name: alert.object.name })}>
											<span class="when" title={alert.notAfter ?? undefined}>{alert.notAfter ? relative(alert.notAfter, now) : '—'}</span>
											<span class="tag {alert.health === 'failed' ? 'bad' : 'warn'}">{alert.health === 'failed' ? t('Critical') : t('Warning')}</span>
											<span class="what">
												<span class="message">{alert.detail}</span>
												<span class="muted">{alert.object.namespace ? `${alert.object.namespace} / ` : ''}{alert.object.name}</span>
											</span>
										</button>
									</li>
								{/each}
							</ul>
						</section>
					{/if}

					<OverviewTrend
						cpu={namespacePart(pulse.cpu)}
						memory={namespacePart(pulse.memory)}
						{cpuTrend}
						{memoryTrend}
						formatCpu={cores}
						{namespace}
						{now}
						window={trendWindow}
					/>
				</div>
			</div>
			<OtherContexts />
		</div>
	{:else if !error}
		<div class="loading">{t('Loading the overview…')}</div>
	{/if}
</section>

{#snippet kindRow(kind: KindPulse, index: number)}
	<li>
		<button class:cursor={marked(index)} data-tile={index} onclick={() => activate(index)}>
			<span class="kind-name"><Icon name={KIND_ICONS[kind.kind] ?? 'resource'} />{kindLabel(kind)}</span>
			{#if kind.error}
				<span class="muted" title={kind.error}>{t('No access')}</span>
			{:else if kind.total === 0}
				<span class="muted">{t('None')}</span>
			{:else}
				<span class="kind-counts">
					{#if kind.failed}<span class="bad">{t('{n} failing', { n: kind.failed })}</span>{/if}
					{#if kind.warning}<span class="warn">{t('{n} warning', { n: kind.warning })}</span>{/if}
					<span><strong>{kind.ok}</strong> / {t('{total} healthy', { total: kind.total })}</span>
				</span>
				<span class="bar" aria-hidden="true">
					{#each [['ok', kind.ok], ['warning', kind.warning], ['failed', kind.failed]] as [health, count] (health)}
						{#if Number(count) > 0}<span class="segment {health}" style:flex-grow={count}></span>{/if}
					{/each}
				</span>
			{/if}
		</button>
	</li>
{/snippet}

<style>
	section {
		display: flex;
		flex-direction: column;
		min-height: 0;
		min-width: 0;
	}
	header {
		padding: 20px 24px 16px;
	}
	.heading {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-end;
		justify-content: space-between;
		gap: 10px 16px;
	}
	h1 {
		margin: 0;
		font-size: 26px;
		letter-spacing: -0.03em;
	}
	.subtitle {
		margin: 4px 0 0;
		font-size: 13px;
		color: var(--text-muted);
	}
	.state {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 6px 12px;
	}
	.live {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		font-size: 12px;
		color: var(--ok);
	}
	.dot {
		width: 7px;
		height: 7px;
		border-radius: 50%;
		background: currentColor;
	}
	.tag {
		display: inline-flex;
		align-items: center;
		gap: 5px;
		padding: 2px 7px;
		border-radius: 5px;
		background: var(--surface-2);
		font-size: 11px;
		font-weight: 600;
		white-space: nowrap;
	}
	.tag.warn {
		background: color-mix(in srgb, var(--warn) 15%, var(--surface-1));
		color: var(--warn);
	}
	.tag.bad {
		background: color-mix(in srgb, var(--bad) 13%, var(--surface-1));
		color: var(--bad);
	}
	.error {
		margin: 0 24px 12px;
		padding: 8px 12px;
		border-radius: 8px;
		background: color-mix(in srgb, var(--bad) 12%, var(--surface-1));
		color: var(--bad);
	}
	.loading {
		padding: 40px;
		text-align: center;
		color: var(--text-muted);
	}
	.body {
		flex: 1;
		overflow: auto;
		padding: 0 24px 24px;
	}
	.kpis {
		display: grid;
		grid-template-columns: repeat(5, minmax(0, 1fr));
		border: 1px solid var(--border);
		border-radius: 10px;
		background: var(--surface-1);
		overflow: hidden;
	}
	/* Lines left and above each tile; the box clips those of the first column and row. */
	.kpis > * {
		box-shadow:
			-1px 0 0 var(--border),
			0 -1px 0 var(--border);
	}
	.kpi-cell {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.kinds button.cursor,
	.kinds button:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: -2px;
	}
	.health {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		font-size: 12.5px;
		color: var(--text-muted);
	}
	.columns {
		display: grid;
		grid-template-columns: minmax(0, 1.75fr) minmax(280px, 1fr);
		gap: 20px;
		margin-top: 20px;
		align-items: start;
	}
	.main-column,
	.side-column {
		display: flex;
		flex-direction: column;
		gap: 20px;
		min-width: 0;
	}
	.card {
		border: 1px solid var(--border);
		border-radius: 10px;
		background: var(--surface-1);
		overflow: hidden;
	}
	.card-head {
		display: flex;
		align-items: flex-start;
		justify-content: space-between;
		gap: 12px;
		padding: 16px 20px;
	}
	.card-head p {
		margin: 4px 0 0;
		font-size: 12px;
		color: var(--text-muted);
	}
	h2 {
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 0;
		font-size: 16px;
		letter-spacing: -0.01em;
	}
	.n {
		padding: 0 6px;
		border-radius: 4px;
		background: var(--surface-2);
		font-size: 11px;
		font-weight: 600;
	}
	.link:disabled {
		color: var(--text-muted);
	}
	.link {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		flex: none;
		padding: 4px 0;
		border: none;
		background: none;
		color: var(--accent-strong);
		font-size: 12.5px;
		font-weight: 600;
	}
	.empty {
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 0;
		padding: 0 20px 18px;
		font-size: 12.5px;
		color: var(--text-muted);
	}
	.message {
		font-size: 12.5px;
		color: var(--text-muted);
		overflow-wrap: anywhere;
	}
	.events,
	.kinds {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.events button {
		display: grid;
		grid-template-columns: 52px auto minmax(0, 1fr);
		align-items: start;
		gap: 12px;
		width: 100%;
		padding: 11px 20px;
		border: none;
		border-top: 1px solid var(--border-subtle);
		background: none;
		text-align: left;
	}
	.events button:hover {
		background: color-mix(in srgb, var(--surface-2) 50%, transparent);
	}
	.when {
		font-family: var(--mono);
		font-size: 11.5px;
		color: var(--text-muted);
	}
	.what {
		display: grid;
		gap: 2px;
		min-width: 0;
		font-size: 12px;
	}
	.what .message {
		color: var(--text);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.rows button {
		grid-template-columns: minmax(0, 1fr) auto;
		align-items: center;
	}
	.amount {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		font-size: 12px;
		color: var(--text-muted);
		white-space: nowrap;
	}
	.what .message :global(svg) {
		vertical-align: -2px;
	}
	.sub {
		margin: 0;
		padding: 4px 20px 8px;
		font-size: 12px;
		font-weight: 600;
		color: var(--text-muted);
	}
	.rows + .sub {
		padding-top: 14px;
		border-top: 1px solid var(--border);
	}
	.kinds button {
		display: grid;
		/* The name keeps whole words; the counts wrap first. */
		grid-template-columns: minmax(min-content, 1fr) auto;
		align-items: center;
		gap: 8px 12px;
		width: 100%;
		padding: 11px 20px;
		border: none;
		border-top: 1px solid var(--border-subtle);
		background: none;
		font-size: 13px;
		text-align: left;
	}
	.kinds button:hover {
		background: color-mix(in srgb, var(--surface-2) 50%, transparent);
	}
	.kind-name {
		display: flex;
		align-items: center;
		gap: 10px;
		min-width: 0;
	}
	.kind-counts {
		display: flex;
		flex-wrap: wrap;
		justify-content: flex-end;
		gap: 2px 10px;
		min-width: 0;
		font-size: 12px;
		color: var(--text-muted);
	}
	.kind-counts > span {
		white-space: nowrap;
	}
	.kind-name {
		overflow-wrap: break-word;
	}
	.kinds .fold {
		color: var(--text-muted);
	}
	.kind-counts strong {
		color: var(--text);
	}
	.bar {
		grid-column: 1 / -1;
		display: flex;
		gap: 2px;
		height: 5px;
		border-radius: 3px;
		overflow: hidden;
		background: var(--surface-2);
	}
	.segment {
		flex-basis: 0;
		min-width: 4px;
	}
	.segment.ok {
		background: var(--ok);
	}
	.segment.warning {
		background: var(--warn-mark);
	}
	.segment.failed {
		background: var(--bad);
	}
	.muted {
		color: var(--text-muted);
		font-size: 12px;
	}
	.bad {
		color: var(--bad);
	}
	.warn {
		color: var(--warn);
	}

	@media (max-width: 1100px) {
		/* Three counts above, the two meters below. */
		.kpis {
			grid-template-columns: repeat(6, minmax(0, 1fr));
		}
		.kpis > * {
			grid-column: span 2;
		}
		.kpis > :nth-child(n + 4) {
			grid-column: span 3;
		}
		.columns {
			grid-template-columns: minmax(0, 1fr);
		}
	}
	@media (max-width: 720px) {
		header {
			padding: 16px 12px 12px;
		}
		.body {
			padding: 0 12px 16px;
		}
		.kpis {
			grid-template-columns: repeat(2, minmax(0, 1fr));
		}
		.kpis > *,
		.kpis > :nth-child(n + 4) {
			grid-column: span 1;
		}
		/* The amount goes under the name, so a long one leaves the name its room. */
		.rows button {
			grid-template-columns: minmax(0, 1fr);
			gap: 4px;
		}
		.amount {
			flex-wrap: wrap;
			white-space: normal;
		}
		.kpis > :nth-child(3) {
			grid-column: span 2;
		}
	}
	/* Text a step bigger on a touch screen, and links a finger can hit. */
	@media (hover: none) and (pointer: coarse) {
		.subtitle,
		.kinds button {
			font-size: 14px;
		}
		.health,
		.link,
		.empty,
		.message {
			font-size: 13.5px;
		}
		.live,
		.card-head p,
		.what,
		.kind-counts,
		.muted {
			font-size: 13px;
		}
		.amount,
		.when {
			font-size: 12.5px;
		}
		h2 {
			font-size: 17px;
		}
		.link {
			min-height: 36px;
		}
	}
</style>
