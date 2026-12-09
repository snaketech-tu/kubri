<script lang="ts" module>
	/** Schemas by context and resource: a kind's schema does not change while connected. */
	const schemas = new Map<string, Promise<KindSchema | null>>();
	const FIELD_HELP_KEY = 'kubri.fieldHelp';
</script>

<script lang="ts">
	import { midSentence, t } from '../i18n';
	import { every } from '../poll';
	import { store, stored } from '../storage';
	import { tick, untrack } from 'svelte';
	import { parse, stringify } from 'yaml';
	import { canEdit, copyLines, save } from '../actions';
	import { hasCharts } from '../charts';
	import { backend, type EventInfo, type KubeObject, type ObjectRef, type Preview, type Reference, type TerminalMode } from '../api';
	import { autoscalerCause } from '../causes';
	import { showSecrets } from '../api/device';
	import { dock } from '../dock.svelte';
	import { errorMessage, isNotFound, workloadPrefix } from '../format';
	import { drafts } from '../navigation.svelte';
	import { session } from '../session.svelte';
	import { focusForKeys, forControl } from '../keys';
	import { canPortForward, containerNames, hasLogs, hasUsers, isPods, isServices } from '../pods';
	import { clampWidth, followDrag } from '../resize';
	import { app, type Details, type DetailsTab } from '../state.svelte';
	import { cellTone } from '../status';
	import { drill, drillLabel, objectActions, subjectOf } from '../objects';
	import type { FieldPath, KindSchema } from '../schema';
	import { changedMeaningfully, comparable, threeWay } from '../threeway';
	import ActionBar from './ActionBar.svelte';
	import CauseCard from './CauseCard.svelte';
	import Describe from './Describe.svelte';
	import DiffView from './DiffView.svelte';
	import EventTimeline from './EventTimeline.svelte';
	import FieldHelp from './FieldHelp.svelte';
	import ForwardPorts from './ForwardPorts.svelte';
	import StatusSummary from './StatusSummary.svelte';
	import Icon from './Icon.svelte';
	import LogView from './LogView.svelte';
	import ManagedNote from './ManagedNote.svelte';
	import MetricsPanel from './MetricsPanel.svelte';
	import PodSummary from './PodSummary.svelte';
	import UsageGlance from './UsageGlance.svelte';
	import ServiceSummary from './ServiceSummary.svelte';
	import RolloutHistory from './RolloutHistory.svelte';
	import ViewSummary from './ViewSummary.svelte';
	import TerminalView from './TerminalView.svelte';
	import YamlEditor from './YamlEditor.svelte';

	let { details }: { details: Details } = $props();

	const REFRESH = 15_000;

	let object = $state<KubeObject | null>(null);
	let events = $state<EventInfo[]>([]);
	let error = $state<string | null>(null);
	let showManaged = $state(false);
	let saveError = $state<string | null>(null);
	let saving = $state(false);
	// Ages count to when a snapshot was taken.
	let now = $state(app.now());
	let editor = $state<ReturnType<typeof YamlEditor>>();

	/** On a remote device: shows it the values of Secrets, once its passkey confirmed it. */
	async function reveal() {
		try {
			await showSecrets(true);
			details.decoded = true;
			await load();
		} catch (err) {
			app.toast(errorMessage(err), 'bad');
		}
	}

	async function load() {
		try {
			const obj = await backend.call('getObject', { target: details.target });
			object = obj;
			error = null;
			now = app.now();
			if (obj.metadata.uid) {
				events = await backend.call('events', { namespace: details.target.namespace, uid: obj.metadata.uid }).catch(() => events);
			}
		} catch (err) {
			error = errorMessage(err);
		}
	}

	$effect(() => {
		void details.target;
		object = null;
		events = [];
		void load();
		return every(REFRESH, () => {
			if (details.editing) void watchServer();
			else if (['describe', 'events', 'yaml'].includes(details.tab)) void load();
		});
	});

	/** What uses the object, as k9s `u` finds it, looked up when Describe shows; or why not. */
	let usedBy = $state<Reference[] | { error: string } | 'loading'>('loading');
	$effect(() => {
		const target = details.target;
		usedBy = 'loading';
		if (!hasUsers(details.resource) || details.tab !== 'describe') return;
		let current = true;
		backend
			.call('usedBy', { target })
			.then((refs) => current && (usedBy = refs))
			.catch((err: unknown) => current && (usedBy = { error: errorMessage(err) }));
		return () => {
			current = false;
		};
	});

	// Logs and shells keep running in the background once opened, until another object is shown.
	let opened = $state({ logs: false, shell: false });
	/** Containers picked in Describe, for the logs and the shell to switch to. */
	let picked = $state<{
		logs: { name: string; previous?: boolean } | null;
		shell: { name: string; mode?: TerminalMode } | null;
	}>({
		logs: null,
		shell: null
	});
	$effect(() => {
		void details.target;
		opened = { logs: false, shell: false };
		picked = { logs: null, shell: null };
	});

	// A container asked for when the panel opened, such as a debug container just started.
	$effect(() => {
		const name = details.container;
		if (!name) return;
		untrack(() => {
			picked.shell = { name, mode: details.mode };
			details.container = undefined;
		});
	});

	function openContainer(name: string, tab: 'logs' | 'shell') {
		picked[tab] = { name };
		app.showDetails(details.resource, details.target, tab);
	}

	/** The logs of one container, of the instance that ended or the current one. */
	function openLogs(name: string, previous: boolean) {
		picked.logs = { name, previous };
		app.showDetails(details.resource, details.target, 'logs', { previous });
	}
	$effect(() => {
		if (details.tab === 'logs' || details.tab === 'shell') opened[details.tab] = true;
	});

	const logs = $derived(hasLogs(details.resource, object));
	const charts = $derived(hasCharts(details.resource) && (app.integrations.has('prometheus') || app.integrations.has('grafana')));
	// Shells change what runs in the cluster, so read-only leaves them out.
	const shell = $derived(isPods(details.resource) && !app.readOnly);
	const containers = $derived(containerNames(object));
	const targetKey = $derived(JSON.stringify(details.target));

	function close() {
		app.details = null;
		app.layout.maximized = false;
	}

	/** The name just copied, which shows a check mark on the copy button for a moment. */
	let copied = $state<string | null>(null);
	let copiedTimer: ReturnType<typeof setTimeout> | undefined;
	async function copyName() {
		const name = details.target.name;
		if (!(await copyLines([name]))) return;
		copied = name;
		clearTimeout(copiedTimer);
		copiedTimer = setTimeout(() => (copied = null), 1500);
	}
	$effect(() => () => clearTimeout(copiedTimer));

	/** Logs and shells, which take the place of the list unless kept beside it. */
	const tool = $derived(details.tab === 'logs' || details.tab === 'shell');

	/** Why an autoscaler does not scale, and the workload it scales, where its requests are set. */
	const scaling = $derived.by((): { cause: NonNullable<ReturnType<typeof autoscalerCause>>; workload: ObjectRef | undefined } | null => {
		if (object?.kind !== 'HorizontalPodAutoscaler') return null;
		const cause = autoscalerCause(object);
		if (!cause) return null;
		const ref = (object.spec as { scaleTargetRef?: { apiVersion?: string; kind: string; name: string } } | undefined)?.scaleTargetRef;
		const group = ref?.apiVersion?.includes('/') ? ref.apiVersion.split('/')[0] : '';
		const resource = ref && app.resources.find((r) => r.kind === ref.kind && r.group === group);
		const workload = ref && resource ? { ...details.target, resource: { group, version: resource.version, plural: resource.plural }, name: ref.name } : undefined;
		return { cause, workload };
	});

	const MIN_WIDTH = 320;
	let aside = $state<HTMLElement>();
	let width = $state(0);

	/** Sets the width beside the list, keeping 320px for each side. */
	function resize(width: number) {
		const room = aside?.parentElement?.clientWidth ?? window.innerWidth;
		app.layout.panelWidth = clampWidth(width, MIN_WIDTH, room - MIN_WIDTH);
	}

	/** Drags the left edge of the panel. */
	function onpointerdown(e: PointerEvent) {
		if (!aside) return;
		const right = aside.getBoundingClientRect().right;
		followDrag(e, (x) => resize(right - x));
	}

	function onresizekey(e: KeyboardEvent) {
		const step = e.shiftKey ? 80 : 20;
		if (e.key === 'ArrowLeft') resize(width + step);
		else if (e.key === 'ArrowRight') resize(width - step);
		else if (e.key === 'Home') app.layout.panelWidth = null;
		else return;
		e.preventDefault();
		e.stopPropagation();
	}

	const yamlText = $derived.by(() => {
		if (!object) return '';
		const copy = structuredClone($state.snapshot(object)) as KubeObject;
		if (!showManaged) delete copy.metadata.managedFields;
		return stringify(copy, { lineWidth: 0 });
	});

	/** The kind's schema, for completion, validation and the field help. */
	let schema = $state<KindSchema | null>(null);
	let cursor = $state<FieldPath>([]);
	let fieldHelp = $state(stored(FIELD_HELP_KEY) !== 'off');

	$effect(() => {
		if (details.tab !== 'yaml') return;
		const resource = details.resource;
		const key = JSON.stringify([app.cluster?.context, resource.group, resource.version, resource.plural]);
		if (!schemas.has(key)) schemas.set(key, backend.call('schema', { resource }).catch(() => null));
		let current = true;
		schema = null;
		void schemas.get(key)?.then((found) => current && (schema = found));
		return () => {
			current = false;
		};
	});

	function toggleFieldHelp() {
		fieldHelp = !fieldHelp;
		store(FIELD_HELP_KEY, fieldHelp ? 'on' : 'off');
	}

	/** The object as it is on the server now, fetched while editing to notice changes made meanwhile. */
	let latest = $state<KubeObject | null>(null);
	/** Changes made on the server since editing began, beyond status updates. */
	const serverChanged = $derived(
		!!latest &&
			!!object &&
			latest.metadata.resourceVersion !== object.metadata.resourceVersion &&
			changedMeaningfully($state.snapshot(object), $state.snapshot(latest))
	);
	/** Their changes and mine side by side, with the draft rebased onto theirs. */
	let compare = $state<{ mine: unknown; merged: unknown; conflicts: string[] } | null>(null);

	async function watchServer() {
		if (details.tab !== 'yaml' || saving) return;
		try {
			latest = await backend.call('getObject', { target: details.target });
		} catch {
			// The save will tell.
		}
	}

	$effect(() => {
		if (!details.editing) {
			latest = null;
			compare = null;
		}
	});

	async function showCompare() {
		await watchServer();
		if (!editor || !object || !latest) return;
		let mine: KubeObject;
		try {
			mine = parse(editor.text());
		} catch (err) {
			saveError = t('Invalid YAML: {error}', { error: errorMessage(err) });
			return;
		}
		const base = $state.snapshot(object);
		const theirs = $state.snapshot(latest);
		if (!showManaged) delete theirs.metadata.managedFields;
		const { merged, conflicts } = threeWay(base, mine, theirs);
		review = null;
		compare = { mine, merged, conflicts };
	}

	/** Takes their version as the new starting point and puts my changes back on top. */
	async function rebase() {
		if (!compare || !latest || !editor) return;
		const merged = stringify(compare.merged, { lineWidth: 0 });
		object = latest;
		compare = null;
		latest = null;
		// The editor is hidden while comparing; it takes focus once shown again.
		await tick();
		editor.replace(merged);
		saveError = null;
		app.toast(t('Your changes now apply to the latest version'));
	}

	let compareButton = $state<HTMLButtonElement>();

	/** A dry run of the edit, shown as a diff before it is saved. */
	let review = $state<{ text: string; preview: Preview } | null>(null);

	/**
	 * Saves the YAML: first as a dry run whose diff the user reviews, then for real. `reviewed`
	 * skips the dry run, as when saving is chosen while leaving the edit.
	 */
	async function onsave(text: string, reviewed = false): Promise<boolean> {
		if (saving) return false;
		let value: KubeObject;
		try {
			value = parse(text);
		} catch (err) {
			saveError = t('Invalid YAML: {error}', { error: errorMessage(err) });
			return false;
		}
		// Another name or namespace would save a different object; another resourceVersion would
		// overwrite changes made since the edit began.
		const meta = value && typeof value === 'object' ? value.metadata : undefined;
		if (
			meta?.name !== details.target.name ||
			meta?.namespace !== object?.metadata.namespace ||
			meta?.resourceVersion !== object?.metadata.resourceVersion
		) {
			saveError = t('Keep the name, namespace and resourceVersion as they are.');
			return false;
		}
		if (serverChanged) {
			// Where the notice above the editor says so already, lead to its Compare button.
			if (compareButton) focusForKeys(compareButton);
			else saveError = t('Someone changed this object since you started editing. Compare and take their changes first.');
			return false;
		}
		// The server only updated the status meanwhile: the edit still applies to the latest version.
		if (latest && meta && latest.metadata.resourceVersion !== meta.resourceVersion) {
			meta.resourceVersion = latest.metadata.resourceVersion;
		}
		if (!reviewed && review?.text !== text) {
			saving = true;
			saveError = null;
			try {
				review = { text, preview: await backend.call('preview', { target: details.target, change: { type: 'replace', value } }) };
			} catch (err) {
				saveError = t('The API server would refuse this: {error}', { error: errorMessage(err) });
			} finally {
				saving = false;
			}
			return false;
		}
		saving = true;
		drafts.saving = true;
		saveError = null;
		const ok = await save(details.target, value);
		saving = false;
		drafts.saving = false;
		if (ok) {
			review = null;
			drafts.dirty = false;
			details.editing = false;
			void load();
		} else {
			saveError = t('Saving failed. Your draft is still here. Review the error before retrying.');
		}
		return ok;
	}

	/** Stops editing; with unsaved changes, asks first. */
	function cancel() {
		if (review || compare) {
			review = null;
			compare = null;
			return;
		}
		if (drafts.block(cancel)) return;
		details.editing = false;
		saveError = null;
	}

	function tab(value: DetailsTab) {
		app.showDetails(details.resource, details.target, value);
	}

	/** The key that opens each tab, as the actions and the status bar show it; in the tab's tooltip. */
	const TAB_KEYS: Partial<Record<DetailsTab, string>> = { describe: 'd', yaml: 'y', metrics: 'm', logs: 'l', shell: 's' };

	function tabLabel(value: DetailsTab): string {
		switch (value) {
			case 'describe':
				return t('Overview');
			case 'events':
				return t('Events');
			case 'yaml':
				return 'YAML';
			case 'metrics':
				return t('Metrics');
			case 'logs':
				return t('Logs');
			case 'shell':
				return t('Shell');
		}
	}

	/** The tabs on offer, in their order, for the arrow keys. */
	const tabs = $derived<DetailsTab[]>([
		'describe',
		'events',
		'yaml',
		...(charts ? (['metrics'] as const) : []),
		...(logs ? (['logs'] as const) : []),
		...(shell ? (['shell'] as const) : [])
	]);

	/** Where the focus was before it came into the inspector, to go back to with Esc. */
	let cameFrom: HTMLElement | null = null;
	function onfocusin(e: FocusEvent) {
		const from = e.relatedTarget as HTMLElement | null;
		if (from && !aside?.contains(from)) cameFrom = from;
	}

	function focusTab() {
		void tick().then(() => {
			const active = aside?.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]');
			if (active) focusForKeys(active);
		});
	}

	/** What scrolls on the tab shown: its page, or the YAML. */
	function scroller() {
		return aside?.querySelector<HTMLElement>('.body .scroll, .body .cm-scroller') ?? null;
	}

	/**
	 * The keys while the focus is in the inspector: ← → change the tab, the browser scrolls with
	 * ↑ ↓ and the page keys, j k g G scroll as in the lists, and Esc goes back to where the focus
	 * came from. The list behind does not see these keys, so it keeps its row. Logs, the shell,
	 * the editor and fields keep their own keys; the action keys (y, e, Ctrl+D …) still work.
	 */
	function onkeys(e: KeyboardEvent) {
		if (e.ctrlKey || e.metaKey || e.altKey || e.defaultPrevented) return;
		const el = e.target as HTMLElement;
		if (forControl(e) || el.closest('.tool')) return;
		const onTab = el.getAttribute('role') === 'tab';
		const step = (delta: number) => {
			const at = tabs.indexOf(details.tab);
			tab(tabs[(at + delta + tabs.length) % tabs.length]);
			focusTab();
		};
		switch (e.key) {
			case 'ArrowLeft':
				step(-1);
				break;
			case 'ArrowRight':
				step(1);
				break;
			case 'Home':
			case 'End':
				if (!onTab) {
					// The browser goes to the top or bottom of what scrolls.
					e.stopPropagation();
					return;
				}
				tab(e.key === 'Home' ? tabs[0] : tabs[tabs.length - 1]);
				focusTab();
				break;
			case 'ArrowDown':
				if (onTab) {
					scroller()?.focus();
					break;
				}
				e.stopPropagation();
				return;
			case 'ArrowUp':
			case 'PageUp':
			case 'PageDown':
			case ' ':
				e.stopPropagation();
				return;
			case 'j':
			case 'k':
				scroller()?.scrollBy({ top: e.key === 'j' ? 40 : -40 });
				break;
			case 'g':
			case 'G': {
				const box = scroller();
				box?.scrollTo({ top: e.key === 'g' ? 0 : box.scrollHeight });
				break;
			}
			case 'Escape':
				if (cameFrom?.isConnected) cameFrom.focus();
				else (document.activeElement as HTMLElement | null)?.blur();
				cameFrom = null;
				break;
			default:
				return;
		}
		e.preventDefault();
		e.stopPropagation();
	}

	/** Moves the logs or shell into the workspace, where they keep running while you browse. */
	function keep() {
		const kind = details.tab;
		if (kind !== 'logs' && kind !== 'shell') return;
		const container = picked[kind]?.name ?? details.container;
		dock.add({
			kind,
			resource: details.resource,
			target: details.target,
			...(container ? { container } : {}),
			...(kind === 'logs' ? { previous: picked.logs?.previous ?? details.previous } : { mode: picked.shell?.mode ?? details.mode })
		});
		opened[kind] = false;
		tab('describe');
	}

	// What leaving the edit does: save the editor's text, or drop it.
	$effect(() => {
		drafts.save = () => (editor ? onsave(editor.text(), true) : Promise.resolve(false));
		drafts.discard = () => {
			details.editing = false;
			review = null;
			compare = null;
			saveError = null;
		};
		return () => {
			drafts.save = null;
			drafts.discard = null;
			drafts.dirty = false;
		};
	});

	/** A pod's state in a word, as its list shows it: why a container waits, or else the phase. */
	const status = $derived.by(() => {
		if (object?.kind !== 'Pod') return null;
		const statuses: any[] = [
			...(object.status?.initContainerStatuses ?? []),
			...(object.status?.containerStatuses ?? [])
		];
		const reason = statuses.map((s) => s.state?.waiting?.reason ?? s.state?.terminated?.reason).find(Boolean);
		const text: string | undefined = object.metadata.deletionTimestamp ? 'Terminating' : (reason ?? object.status?.phase);
		return text ? { text, tone: cellTone('Status', text) } : null;
	});

	/** The tabs show these already. */
	const TABS = new Set(['describe', 'yaml', 'metrics', 'logs', 'shell', 'usedBy']);

	const actions = $derived(
		objectActions(subjectOf(details.resource, details.target, object), {
			show: (tab, extra) => app.showDetails(details.resource, details.target, tab, extra),
			enter: drillLabel(details.resource) ? () => void drill(details.resource, details.target) : undefined,
			namespace: app.namespace
		}).filter((a) => !a.id || !TABS.has(a.id))
	);

	const warnings = $derived(events.filter((e) => e.kind === 'Warning').length);
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<aside
	aria-label={t('{kind} inspector', { kind: details.resource.kind })}
	data-inspector
	class:compact={tool}
	bind:this={aside}
	bind:clientWidth={width}
	{onfocusin}
	onkeydown={onkeys}
>
	{#if !app.panelWide}
		<!-- A focusable separator is a widget: it takes the arrow keys. -->
		<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
		<div
			class="resize"
			role="separator"
			aria-orientation="vertical"
			aria-label={t('Resize the inspector')}
			aria-valuenow={width}
			aria-valuemin={MIN_WIDTH}
			tabindex="0"
			title={t('Drag to resize, double-click for the default width')}
			{onpointerdown}
			ondblclick={() => (app.layout.panelWidth = null)}
			onkeydown={onresizekey}
		></div>
	{/if}
	<header>
		<div class="title">
			<span class="kind">{t('{kind} inspector', { kind: details.resource.kind })}</span>
			<div class="name">
				<h2 title={details.target.name}>{details.target.name}</h2>
				<button
					class="copy"
					class:done={copied === details.target.name}
					onclick={copyName}
					onmousedown={(e) => e.preventDefault()}
					title={t('Copy name')}
					aria-label={t('Copy name')}><Icon name={copied === details.target.name ? 'check' : 'copy'} size={15} /></button
				>
			</div>
			<p class="context-path">
				{#if app.cluster}
					{@const label = app.prefs.contextName(app.cluster.context)}
					{#if app.page === 'pulses'}
						<button onclick={() => (app.contextMenuOpen = true)} title="{t('Switch context')} (Ctrl+Shift+C)">{label}</button>
					{:else}
						<button onclick={() => app.showPulses()} title={t('Overview')}>{label}</button>
					{/if}
					/
				{/if}
				{#if details.target.namespace}
					<button onclick={() => app.namespacePickRequest++} title={t('Namespace (:ns, 0 for all)')}>{details.target.namespace}</button>
				{:else}
					{t('cluster-wide')}
				{/if}
			</p>
			{#if status}
				<p class="status {status.tone}">
					<Icon name={status.tone === 'ok' ? 'ok' : status.tone === 'bad' ? 'critical' : 'pending'} size={15} />
					{status.text}
				</p>
			{:else if !object && isPods(details.resource)}
				<!-- Keeps the line of the status while the pod loads, so the tabs do not move. -->
				<p class="status" aria-hidden="true">&nbsp;</p>
			{/if}
		</div>
		<div class="window">
			{#if tool}
				<button
					class="icon"
					onclick={keep}
					onmousedown={(e) => e.preventDefault()}
					title={details.tab === 'shell'
						? t('Move to the workspace, where the shell keeps running while you browse')
						: t('Move to the workspace, where the logs keep running while you browse')}
					aria-label={t('Move to the workspace')}><Icon name="popout" size={16} /></button
				>
			{/if}
			{#if tool && !app.layout.maximized}
				<button
					class="icon beside"
					class:on={app.layout.toolsBeside}
					onclick={() => (app.layout.toolsBeside = !app.layout.toolsBeside)}
					onmousedown={(e) => e.preventDefault()}
					title={details.tab === 'shell'
						? app.layout.toolsBeside
							? t('Hide the list and give the whole width to the shell')
							: t('Show the list beside the shell')
						: app.layout.toolsBeside
							? t('Hide the list and give the whole width to the logs')
							: t('Show the list beside the logs')}
					aria-label={t('Show the list beside')}
					aria-pressed={app.layout.toolsBeside}><Icon name="resource" size={17} /></button
				>
			{/if}
			<button
				class="icon"
				onclick={() => (app.layout.maximized = !app.layout.maximized)}
				onmousedown={(e) => e.preventDefault()}
				title={app.layout.maximized ? t('Restore (f)') : t('Maximize (f)')}
				aria-label={app.layout.maximized ? t('Restore') : t('Maximize')}>{app.layout.maximized ? '⤡' : '⤢'}</button
			>
			<button class="icon close" onclick={close} title={t('Close (Esc)')} aria-label={t('Close')}><Icon name="close" /></button>
		</div>
	</header>

	<nav aria-label={t('Inspector views')}>
		<div class="tabs" role="tablist" aria-label={t('Inspector views')}>
			{#each tabs as value (value)}
				<button
					role="tab"
					aria-selected={details.tab === value}
					tabindex={details.tab === value ? 0 : -1}
					class:active={details.tab === value}
					onclick={() => tab(value)}
					title={TAB_KEYS[value] ? `${tabLabel(value)} (${TAB_KEYS[value]})` : undefined}
				>
					{tabLabel(value)}
					{#if value === 'events'}<span class="n" class:alert={warnings}>{events.length}</span>{/if}
				</button>
			{/each}
		</div>
		<span class="spacer"></span>
		{#if details.tab === 'yaml'}
			<span class="view" role="group" aria-label={t('Show in the YAML')}>
				<span class="view-label" aria-hidden="true">{t('Show')}</span>
				<span class="segmented">
					<button
						aria-pressed={showManaged}
						disabled={details.editing}
						onclick={() => (showManaged = !showManaged)}
						title={t('The fields the server keeps on which client set what')}
					>
						{t('Managed fields')}
					</button>
					{#if schema}
						<button aria-pressed={fieldHelp} onclick={toggleFieldHelp} title={t('What the field under the cursor means, below the editor')}>
							{t('Field help')}
						</button>
					{/if}
				</span>
			</span>
			{#if details.editing && compare}
				<button class="secondary" onclick={() => (compare = null)}>{t('Back to editing')}</button>
				<button class="primary" onclick={rebase}>{t('Apply mine to theirs')}</button>
			{:else if details.editing && review}
				<button class="secondary" onclick={() => (review = null)}>{t('Back to editing')}</button>
				<button class="primary" disabled={saving} onclick={() => review && onsave(review.text, true)}>
					{saving ? t('Saving…') : t('Save')}
				</button>
			{:else if details.editing}
				<button class="secondary" onclick={() => cancel()}>{t('Cancel')}</button>
				<button class="primary" disabled={saving} onclick={() => editor && onsave(editor.text())}>
					{saving ? t('Checking…') : t('Review & save')} <kbd>Ctrl+S</kbd>
				</button>
			{:else if canEdit(details.resource) && !app.readOnly}
				<button class="secondary" onclick={() => (details.editing = true)} disabled={!object}>{t('Edit')} <kbd>e</kbd></button>
			{/if}
		{/if}
	</nav>
	<!-- The object's actions, in one place at the top; logs and shells have their own tools there. -->
	{#if !tool}
		<div class="actions">
			<ActionBar {actions} hints={false} compact max={3} />
		</div>
	{/if}

	{#if error && isNotFound(error)}
		{@const prefix = isPods(details.resource) ? workloadPrefix(details.target.name) : null}
		<div class="banner gone" role="alert">
			<span>
				{t('This {kind} no longer exists.', { kind: midSentence(details.resource.kind) })}
				{#if prefix}{t('A rollout or restart has probably replaced it.')}{/if}
			</span>
			{#if prefix}
				<button onclick={() => app.open(details.resource, details.target.namespace ?? 'all', prefix)}>
					{t('Show current pods')}
				</button>
			{/if}
		</div>
	{:else if error}
		<div class="banner">{error}</div>
	{/if}
	{#if saveError}
		<div class="banner">{saveError}</div>
	{/if}
	{#if details.editing && details.tab === 'yaml'}
		<ManagedNote target={details.target} />
	{/if}
	{#if details.editing && serverChanged && !compare && details.tab === 'yaml'}
		<div class="banner notice" role="status">
			<span>{t('Someone changed this object on the server since you started editing. Compare and take their changes before you save.')}</span>
			<button class="secondary" bind:this={compareButton} onclick={showCompare}>{t('Compare')}</button>
		</div>
	{/if}

	<div class="body">
		{#key targetKey}
			{#if opened.logs && logs}
				<div class="tool" class:hidden={details.tab !== 'logs'}>
					<LogView
						target={details.target}
						{containers}
						previous={details.previous}
						container={picked.logs}
						active={details.tab === 'logs' && dock.focused === null}
						pod={isPods(details.resource) ? object : null}
					/>
				</div>
			{/if}
			{#if opened.shell && shell}
				<div class="tool" class:hidden={details.tab !== 'shell'}>
					<TerminalView target={details.target} {containers} mode={details.mode} container={picked.shell} />
				</div>
			{/if}
		{/key}
		{#if details.tab === 'logs' || details.tab === 'shell'}
			<!-- Shown above. -->
		{:else if details.tab === 'metrics' && charts}
			<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
			<div class="scroll" tabindex="0">
				{#key targetKey}<MetricsPanel target={details.target} />{/key}
			</div>
		{:else if !object}
			{#if !error}<p class="muted">{t('Loading…')}</p>{/if}
		{:else if details.tab === 'describe'}
			<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
			<div class="scroll" tabindex="0">
				<ManagedNote target={details.target} />
				{#if isPods(details.resource)}<UsageGlance target={details.target} />{/if}
				<StatusSummary {object} target={details.target} {now} />
				<ViewSummary {object} resource={details.resource} {now} />
				<PodSummary {object} target={details.target} onlogs={logs ? openLogs : undefined} />
				{#if scaling}
					<div class="causes">
						<CauseCard cause={scaling.cause} target={details.target} {object} workload={scaling.workload} />
					</div>
				{/if}
				{#if isServices(details.resource)}<ServiceSummary {object} target={details.target} />{/if}
				<!-- A port-forward listens on the computer Kubri runs on; a snapshot has no cluster to reach. -->
				{#if canPortForward(details.resource) && !session.remote && app.cluster && !app.cluster.snapshot}
					<ForwardPorts {object} target={details.target} />
				{/if}
				<Describe
					{object}
					{events}
					{now}
					decoded={details.decoded ?? false}
					ondecode={() => (details.decoded = !details.decoded)}
					onreveal={session.remote ? () => void reveal() : undefined}
					oncontainer={openContainer}
					onevents={() => tab('events')}
					{shell}
					usedBy={hasUsers(details.resource) ? usedBy : undefined}
				/>
				{#if details.resource.group === 'apps' && ['deployments', 'statefulsets', 'daemonsets'].includes(details.resource.plural)}<RolloutHistory target={details.target} {now} />{/if}
			</div>
		{:else if details.tab === 'events'}
			<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
			<div class="scroll events" tabindex="0">
				<EventTimeline {events} {now} />
			</div>
		{:else}
			{#if compare && object && latest}
				<div class="review">
					<p>
						{compare.conflicts.length
							? t('Their changes are on the server now. Applying yours to theirs keeps both, except where you both changed the same field: there yours win. Nothing is saved until you review and save.')
							: t('Their changes are on the server now. Applying yours to theirs keeps both. Nothing is saved until you review and save.')}
					</p>
					{#if compare.conflicts.length}
						<p class="conflicts">
							{t('Both changed:')} {#each compare.conflicts as path, i (path)}{i ? ', ' : ''}<code>{path || t('the whole object')}</code>{/each}
						</p>
					{/if}
					<h3>{t('Their changes')}</h3>
					<DiffView before={comparable($state.snapshot(object))} after={comparable($state.snapshot(latest))} maxHeight="none" />
					<h3>{t('Your changes')}</h3>
					<DiffView before={comparable($state.snapshot(object))} after={comparable(compare.mine)} maxHeight="none" />
				</div>
			{:else if review}
				<div class="review">
					<p>{t('Review the changes before saving. The API server checked them in a dry run.')}</p>
					<DiffView before={review.preview.before} after={review.preview.after} maxHeight="none" />
				</div>
			{/if}
			<!-- Hidden, not closed, while the diff is up: the draft stays as it is. -->
			<div class="editor" class:hidden={review || compare}>
				{#key showManaged}
					<YamlEditor
						value={yamlText}
						readonly={!details.editing}
						{schema}
						oncursor={(path) => (cursor = path)}
						onsave={(text) => onsave(text)}
						oncancel={cancel}
						onchange={(dirty) => (drafts.dirty = dirty)}
						bind:this={editor}
					/>
				{/key}
				{#if schema && fieldHelp}
					<FieldHelp {schema} path={cursor} />
				{/if}
			</div>
		{/if}
	</div>
</aside>

<style>
	.causes {
		padding: 16px 20px 0;
	}
	aside {
		position: relative;
		display: flex;
		flex-direction: column;
		min-height: 0;
		min-width: 0;
		border-left: 1px solid var(--border);
		background: var(--surface-1);
	}
	header {
		display: flex;
		align-items: flex-start;
		justify-content: space-between;
		gap: 12px;
		padding: 18px 16px 12px 20px;
	}
	.resize {
		position: absolute;
		z-index: 2;
		top: 0;
		bottom: 0;
		left: -4px;
		width: 8px;
		cursor: col-resize;
		touch-action: none;
	}
	.resize:hover,
	.resize:focus-visible {
		outline: none;
		background: linear-gradient(to right, transparent 3px, var(--accent) 3px, var(--accent) 5px, transparent 5px);
	}
	/* Narrow windows give the inspector the whole width anyway. */
	@media (max-width: 1100px) {
		.resize,
		.beside {
			display: none;
		}
	}
	/* Logs and shells want the height: the title takes one line. */
	.compact header {
		align-items: center;
		padding: 10px 12px 8px 20px;
	}
	.compact .title {
		display: flex;
		flex-wrap: wrap;
		align-items: baseline;
		gap: 4px 12px;
	}
	.compact .kind {
		display: none;
	}
	.compact .name,
	.compact .context-path,
	.compact .status {
		margin: 0;
	}
	.icon.on {
		background: var(--surface-2);
		color: var(--accent-strong);
	}
	.context-path {
		margin: 4px 0 0;
		font-size: 12px;
		color: var(--text-muted);
		overflow-wrap: anywhere;
	}
	.context-path button {
		padding: 0;
		border: none;
		background: none;
		color: inherit;
		font: inherit;
	}
	.context-path button:hover {
		color: var(--accent-strong);
		text-decoration: underline;
	}
	.status {
		display: flex;
		align-items: center;
		gap: 6px;
		margin: 8px 0 0;
		font-size: 12.5px;
		font-weight: 600;
	}
	.status.ok {
		color: var(--ok);
	}
	.status.warn {
		color: var(--warn);
	}
	.status.bad {
		color: var(--bad);
	}
	.n {
		margin-left: 2px;
		padding: 0 5px;
		border-radius: 4px;
		background: var(--surface-2);
		font-size: 11px;
		font-weight: 600;
	}
	.n.alert {
		background: color-mix(in srgb, var(--bad) 12%, var(--surface-1));
		color: var(--bad);
	}
	.scroll {
		overflow: auto;
	}
	.events {
		padding: 18px 20px;
	}
	.title {
		min-width: 0;
	}
	.kind {
		font-size: 11px;
		font-weight: 650;
		letter-spacing: 0.1em;
		text-transform: uppercase;
		color: var(--text-muted);
	}
	.name {
		display: flex;
		align-items: center;
		gap: 4px;
		min-width: 0;
		margin: 6px 0 0;
	}
	h2 {
		flex: 0 1 auto;
		min-width: 0;
		margin: 0;
		font-size: 16px;
		font-family: var(--mono);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.copy {
		display: grid;
		flex: none;
		place-items: center;
		width: 26px;
		height: 26px;
		padding: 0;
		border: none;
		border-radius: 6px;
		background: none;
		color: var(--text-muted);
	}
	.copy:hover {
		background: var(--surface-2);
		color: var(--text);
	}
	.copy.done {
		color: var(--ok);
	}
	.window {
		display: flex;
		gap: 2px;
	}
	.icon {
		display: grid;
		place-items: center;
		width: 30px;
		height: 30px;
		padding: 0;
		border: none;
		border-radius: 6px;
		background: none;
		font-size: 16px;
		color: var(--text-muted);
	}
	.icon.close {
		font-size: 20px;
	}
	.icon:hover {
		background: var(--surface-2);
	}
	/* Narrow windows scroll the tabs rather than the page. */
	nav {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 4px;
		padding: 0 16px 0 14px;
		border-bottom: 1px solid var(--border);
	}
	nav > * {
		flex: none;
	}
	.tabs {
		display: contents;
	}
	.scroll:focus-visible {
		outline-offset: -2px;
	}
	.tabs > button {
		flex: none;
		padding: 8px 10px;
		border: none;
		border-bottom: 2px solid transparent;
		background: none;
		color: var(--text-muted);
	}
	.tabs > button.active {
		color: var(--accent-strong);
		border-bottom-color: var(--accent);
		font-weight: 600;
	}
	.spacer {
		flex: 1;
	}
	.actions :global(.bar.compact) {
		padding: 6px 16px 6px 20px;
		border-bottom: 1px solid var(--border-subtle);
	}
	/* On a phone the actions stay at the bottom, where the thumb is, as under the lists. */
	@media (max-width: 720px) {
		.actions {
			order: 1;
		}
		.actions :global(.bar.compact) {
			border-top: 1px solid var(--border-subtle);
			border-bottom: none;
		}
	}
	.view {
		display: flex;
		align-items: center;
		gap: 6px;
		margin-right: 8px;
	}
	.view-label {
		font-size: 12px;
		color: var(--text-muted);
	}
	.view .segmented button:disabled {
		opacity: 0.5;
	}
	.primary,
	.secondary {
		margin: 4px 0;
		padding: 4px 10px;
		border-radius: 6px;
		font-size: 13px;
	}
	.primary {
		border: 1px solid var(--accent);
		background: var(--accent);
		color: var(--on-accent);
	}
	.secondary {
		border: 1px solid var(--border);
		background: var(--surface-1);
	}
	kbd {
		margin-left: 4px;
		font-family: var(--mono);
		font-size: 10px;
		opacity: 0.7;
	}
	.banner {
		margin: 10px 16px 0;
		padding: 8px 12px;
		border-radius: 8px;
		background: color-mix(in srgb, var(--bad) 15%, transparent);
		color: var(--bad);
		font-size: 13px;
	}
	.body {
		flex: 1;
		min-height: 0;
		display: flex;
		flex-direction: column;
	}
	.body > :global(*) {
		flex: 1;
		min-height: 0;
	}
	.tool {
		display: flex;
		flex-direction: column;
	}
	.tool > :global(*) {
		flex: 1;
	}
	.tool.hidden,
	.editor.hidden {
		display: none;
	}
	.editor {
		display: flex;
		flex-direction: column;
	}
	.editor > :global(*) {
		flex: 1;
		min-height: 0;
	}
	.review {
		overflow: auto;
		padding: 12px 16px;
	}
	.review p {
		margin: 0 0 10px;
		color: var(--text-muted);
		font-size: 13px;
	}
	.review h3 {
		margin: 14px 0 6px;
		font-size: 13px;
	}
	.review .conflicts {
		color: var(--warn);
	}
	.banner.gone {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
	}
	.banner.notice {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 10px;
		background: color-mix(in srgb, var(--warn) 15%, transparent);
		color: var(--text);
	}
	.muted {
		padding: 20px;
		color: var(--text-muted);
	}
	/* On a touch screen, closing is the way back to the list: buttons a finger can hit. */
	@media (hover: none) and (pointer: coarse) {
		.icon {
			width: 44px;
			height: 44px;
		}
		.copy {
			width: 40px;
			height: 40px;
		}
		.tabs > button {
			min-height: 44px;
			font-size: 15px;
		}
		.primary,
		.secondary {
			min-height: 40px;
			padding-inline: 14px;
			font-size: 14px;
		}
		.banner,
		.review p,
		.review h3,
		.context-path {
			font-size: 14px;
		}
	}
</style>
