<script lang="ts">
	import { tick, untrack } from 'svelte';
	import { t } from '../i18n';
	import { coreText } from '../i18n/errors';
	import type { Endpoint, Integration } from '../api';
	import { toolStatus, type ConfigurableTool } from '../integration-settings';
	import { openTool } from '../integrations';
	import { app } from '../state.svelte';
	import LabelNamesSettings from './LabelNamesSettings.svelte';
	import PageHeader from './PageHeader.svelte';
	import ToolSettingsForm from './ToolSettingsForm.svelte';

	/** What each tool adds, and the kinds to open for the operators. */
	const ABOUT: Partial<Record<string, { text: string; install?: string; kinds?: { group: string; plural: string; label: string }[] }>> = {
		prometheus: { install: 'https://github.com/prometheus-community/helm-charts/tree/main/charts/kube-prometheus-stack', text: t('Charts of CPU, memory, restarts, network and requests for pods, workloads and nodes (m), and an hour of history in the overview.') },
		grafana: { install: 'https://grafana.com/docs/grafana/latest/setup-grafana/installation/kubernetes/', text: t('The logs of the namespace, pod, workload or Service you pick in Grafana’s Explore, and the dashboards that show it.') },
		loki: { install: 'https://grafana.com/docs/loki/latest/setup/install/helm/', text: t('Log history beyond a pod’s lifetime, in the log workspace.') },
		alertmanager: { install: 'https://github.com/prometheus-community/helm-charts/tree/main/charts/kube-prometheus-stack', text: t('The alerts that fire and their silences, opened from the overview.') },
		flux: {
			install: 'https://fluxcd.io/flux/installation/',
			text: t('Kustomizations, HelmReleases and their sources.'),
			kinds: [
				{ group: 'kustomize.toolkit.fluxcd.io', plural: 'kustomizations', label: 'Kustomizations' },
				{ group: 'helm.toolkit.fluxcd.io', plural: 'helmreleases', label: 'HelmReleases' },
				{ group: 'source.toolkit.fluxcd.io', plural: 'gitrepositories', label: t('Git repositories') }
			]
		},
		argocd: {
			install: 'https://argo-cd.readthedocs.io/en/stable/getting_started/',
			text: t('Applications, their sync state and health, and Argo CD itself from the overview.'),
			kinds: [{ group: 'argoproj.io', plural: 'applications', label: 'Applications' }]
		},
		certManager: {
			install: 'https://cert-manager.io/docs/installation/',
			text: t('Certificates, when they expire, and their issuers.'),
			kinds: [
				{ group: 'cert-manager.io', plural: 'certificates', label: 'Certificates' },
				{ group: 'cert-manager.io', plural: 'issuers', label: 'Issuers' },
				{ group: 'cert-manager.io', plural: 'clusterissuers', label: t('Cluster issuers') }
			]
		}
	};
	/** The tools whose place the settings give, always as cards: each can be pointed at a URL or turned off. */
	const CONFIGURABLE: ConfigurableTool[] = ['prometheus', 'grafana', 'loki'];

	let checking = $state(false);
	/** The tool whose settings are open. */
	let editing = $state<ConfigurableTool | null>(null);
	const context = $derived(app.cluster?.context ?? '');

	async function check() {
		checking = true;
		await app.integrations.load(true);
		checking = false;
	}
	$effect(() => {
		void context;
		editing = null;
		void check();
	});

	// Asked for one tool, as by the Grafana dialog: its settings open, scrolled into view.
	$effect(() => {
		const tool = app.integrationsTool;
		if (!tool || !configurable.some((i) => i.id === tool)) return;
		untrack(() => {
			editing = tool;
			app.integrationsTool = undefined;
		});
		void tick().then(() => document.getElementById(`integration-${tool}`)?.scrollIntoView({ block: 'start' }));
	});

	function saved() {
		editing = null;
		void check();
	}

	const items = $derived(app.integrations.found?.items ?? []);
	const configurable = $derived(CONFIGURABLE.map((id) => items.find((i) => i.id === id)).filter((i) => !!i));
	/** The other tools the cluster runs, as cards; the rest as a short list below. */
	const others = $derived(items.filter((i) => !CONFIGURABLE.includes(i.id as ConfigurableTool)));
	const present = $derived(others.filter((i) => i.source !== 'missing' && i.source !== 'off'));
	const absent = $derived(others.filter((i) => i.source === 'missing' || i.source === 'off'));

	function where(item: Integration): string | null {
		const e = item.endpoint;
		if (!e) return null;
		const service = (s: Endpoint) => (s.via === 'service' ? `${s.namespace}/${s.name}:${s.port}` : s.url);
		if (e.via === 'service') return t('Service {service}, through the API server', { service: service(e) });
		// The Service behind the URL's Ingress, which Kubri asks when the URL does not answer it.
		return e.behind ? t('{url}, else Service {service} behind its Ingress', { url: e.url, service: service(e.behind) }) : e.url;
	}

	/** Grafana opens in the browser also where only the browser reaches it. */
	function opens(item: Integration) {
		return item.id === 'grafana' && !!item.endpoint && (!item.error || !!item.browserOnly);
	}

	function openKind(group: string, plural: string) {
		const resource = app.resources.find((r) => r.group === group && r.plural === plural);
		if (resource) app.open(resource);
	}
</script>

<section class="page">
	<PageHeader crumbs={[t('Integrations')]} prefix="context" title={t('Integrations')} subtitle={t('Tools the cluster runs, found without setup')}>
		{#snippet tools()}
			<button class="btn" onclick={check} disabled={checking}>{checking ? t('Looking…') : t('Look again')}</button>
		{/snippet}
	</PageHeader>

	<div class="body">
		{#if !app.integrations.found}
			<p class="muted">{checking ? t('Looking for Prometheus, Grafana, Loki, Flux, Argo CD and cert-manager…') : t('Kubri could not look for integrations.')}</p>
		{:else}
			<h2 class="section">{t('Metrics, dashboards and logs')}</h2>
			<p class="intro muted">{t('Kubri finds these in the cluster. Change where it finds one, or turn it off, for {context} only.', { context: app.prefs.contextName(context) })}</p>
			<ul class="tools">
				{#each configurable as item (item.id)}
					{@const s = toolStatus(item)}
					{@const about = ABOUT[item.id]}
					{@const tool = item.id as ConfigurableTool}
					<li id="integration-{item.id}">
						<div class="head">
							<strong>{item.name}</strong>
							<span class="status {s.tone}">{s.text}</span>
						</div>
						<p class="about">{about?.text}</p>
						{#if where(item)}<p class="where">{where(item)}</p>{/if}
						{#if item.error}<p class:error={!item.browserOnly} class:note={!!item.browserOnly}>{coreText(item.error)}</p>{/if}
						<div class="kinds">
							{#if opens(item)}
								<button class="btn" onclick={() => openTool('grafana', '/')}>{t('Open Grafana')}</button>
							{/if}
							<button class="btn" aria-expanded={editing === tool} onclick={() => (editing = editing === tool ? null : tool)}>
								{editing === tool ? t('Close settings') : t('Settings…')}
							</button>
							{#if item.source === 'missing' && about?.install}
								<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- a page outside Kubri, not one of its routes -->
								<a href={about.install} target="_blank" rel="noreferrer" aria-label={t('How to install {name}', { name: item.name })}>{t('How to install')}</a>
							{/if}
						</div>
						{#if editing === tool}
							<ToolSettingsForm {tool} {item} onsaved={saved} />
						{/if}
					</li>
				{/each}
			</ul>
			<div class="label-names">
				<LabelNamesSettings onsaved={check} />
			</div>

			{#if present.length}
				<h2 class="section">{t('In this cluster')}</h2>
				<ul class="tools">
					{#each present as item (item.id)}
						{@const s = toolStatus(item)}
						{@const about = ABOUT[item.id]}
						<li>
							<div class="head">
								<strong>{item.name}</strong>
								<span class="status {s.tone}">{s.text}</span>
							</div>
							<p class="about">{about?.text}</p>
							{#if about?.kinds && item.source === 'found'}
								<div class="kinds">
									{#each about.kinds.filter((k) => app.resources.some((r) => r.group === k.group && r.plural === k.plural)) as kind (kind.plural)}
										<button class="btn" onclick={() => openKind(kind.group, kind.plural)}>{kind.label}</button>
									{/each}
								</div>
							{/if}
						</li>
					{/each}
				</ul>
			{/if}
			{#if absent.length}
				<div class="absent">
					<h2 class="section">{present.length ? t('Not in this cluster') : t('None of these runs in this cluster')}</h2>
					<ul>
						{#each absent as item (item.id)}
							{@const about = ABOUT[item.id]}
							<li>
								<strong>{item.name}</strong>
								<span class="muted">{about?.text}</span>
								{#if about?.install}
									<!-- eslint-disable-next-line svelte/no-navigation-without-resolve -- a page outside Kubri, not one of its routes -->
									<a href={about.install} target="_blank" rel="noreferrer" aria-label={t('How to install {name}', { name: item.name })}>{t('How to install')}</a>
								{/if}
							</li>
						{/each}
					</ul>
				</div>
			{/if}
		{/if}
	</div>
</section>

<style>
	.page {
		container: page / inline-size;
		display: flex;
		flex-direction: column;
		min-height: 0;
		height: 100%;
		padding: 0 24px;
	}
	.body {
		container: tools / inline-size;
		flex: 1;
		min-height: 0;
		max-width: 880px;
		padding-bottom: 24px;
		overflow: auto;
	}
	h2.section {
		margin: 0 0 6px;
		color: var(--text-muted);
		font-size: 12px;
		font-weight: 600;
		letter-spacing: 0.04em;
		text-transform: uppercase;
	}
	.tools {
		display: grid;
		gap: 12px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.tools li {
		padding: 14px 16px;
		border: 1px solid var(--border);
		border-radius: 10px;
		background: var(--surface-1);
	}
	.head {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
		gap: 12px;
	}
	.status {
		font-size: 12.5px;
	}
	.status.ok {
		color: var(--ok);
	}
	.status.bad {
		color: var(--bad);
	}
	.status.warn,
	.note {
		color: var(--warn);
	}
	.status.muted,
	.muted,
	.where {
		color: var(--text-muted);
	}
	p {
		margin: 6px 0 0;
		font-size: 12.5px;
	}
	.where {
		font-family: var(--mono);
		font-size: 12px;
	}
	.error {
		color: var(--bad);
	}
	.intro {
		margin: 0 0 10px;
	}
	.label-names {
		margin: 12px 0 24px;
	}
	.kinds a {
		align-self: center;
		font-size: 12.5px;
	}
	.kinds {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
		margin-top: 10px;
	}
	.absent {
		margin-top: 16px;
	}
	.tools + .absent {
		margin-top: 20px;
	}
	.absent:first-child {
		margin-top: 0;
	}
	.absent ul {
		margin: 0;
		padding: 0;
		border: 1px solid var(--border);
		border-radius: 10px;
		background: var(--surface-1);
		list-style: none;
	}
	.absent li {
		display: grid;
		grid-template-columns: 120px minmax(0, 1fr) auto;
		align-items: baseline;
		gap: 4px 14px;
		padding: 9px 14px;
		font-size: 12.5px;
	}
	.absent li + li {
		border-top: 1px solid var(--border-subtle);
	}
	.absent a {
		white-space: nowrap;
	}
	@container tools (max-width: 560px) {
		.absent li {
			grid-template-columns: minmax(0, 1fr) auto;
		}
		.absent li .muted:not(.off) {
			grid-row: 2;
			grid-column: 1 / -1;
		}
	}
</style>
