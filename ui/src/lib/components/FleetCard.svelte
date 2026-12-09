<script lang="ts">
	import type { KindPulse } from '../api';
	import { connectError, serverHost, workloads } from '../fleet';
	import { categoryOf, healthOf, summaryOf, type FleetEntry } from '../fleet-view';
	import { cpuText, memoryText } from '../format';
	import { plural, t } from '../i18n';
	import { meterTone } from '../pulse';
	import { app } from '../state.svelte';
	import HealthIcon from './HealthIcon.svelte';
	import Icon from './Icon.svelte';

	let {
		entry,
		source,
		showSource,
		busy,
		onopen,
		onmenu,
		oncheck,
		onedit,
		onremove
	}: {
		entry: FleetEntry;
		/** The kubeconfig file the context comes from, when known. */
		source: string | null;
		/** Kubri reads more than one kubeconfig file, so the file's name helps tell them apart. */
		showSource: boolean;
		/** This one context is being checked. */
		busy: boolean;
		onopen: () => void;
		onmenu: (e: MouseEvent) => void;
		oncheck: () => void;
		/** Opens the context's settings; left out where they cannot be changed, as on a remote device. */
		onedit?: () => void;
		/** Removes a context added in Kubri; left out where that is not allowed. */
		onremove?: () => void;
	} = $props();

	/** Remove was pressed once, asking to press again. */
	let removing = $state(false);

	const name = $derived(entry.name);
	const settings = $derived(app.prefs.contextSettingsOf(name));
	const c = $derived(entry.cluster);
	const category = $derived(categoryOf(entry));
	const health = $derived(healthOf(category));
	const here = $derived(app.cluster?.context === name);
	const added = $derived(app.contexts.find((x) => x.name === name)?.added);
	const forwards = $derived(app.forwards.filter((f) => f.context === name).length);
	const down = $derived(!!entry.failed || (!!c?.error && !c.version));
	const nodes = $derived(c?.kinds.find((k) => k.kind === 'Node'));
	const pods = $derived(c?.kinds.find((k) => k.kind === 'Pod'));
	const work = $derived(c ? workloads(c.kinds) : null);
	/** Why a count is missing, when the cluster answered but did not list everything. */
	const unlisted = $derived([nodes, pods, work].find((k) => k?.error)?.error ?? null);
	const usage = $derived(
		c?.cpu && c.memory
			? ([
					[t('CPU reserved'), c.cpu, (v: number) => cpuText(v, true)],
					[t('Memory reserved'), c.memory, (v: number) => memoryText(v)]
				] as const)
			: []
	);

	const percent = (part: number, whole: number) => (whole > 0 ? part / whole : 0);
	const counted = (k: KindPulse | null | undefined) => (k && !k.error ? `${k.ok}/${k.total}` : '—');
	const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

	function remove() {
		if (!removing) {
			removing = true;
			return;
		}
		removing = false;
		onremove?.();
	}

	/**
	 * A click anywhere on the card opens the cluster, as its name does; the name's button stays
	 * the way there by keyboard. Buttons and links on the card, and selecting text, keep theirs.
	 */
	function onclick(e: MouseEvent) {
		if (app.connecting || (e.target as Element).closest('button, a, input')) return;
		if (getSelection()?.toString()) return;
		onopen();
	}
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
<article
	class="cluster {health ?? 'checking'}"
	class:current={here}
	class:waiting={category === 'notChecked'}
	style:--context-color={settings.color || null}
	data-card={name}
	{onclick}
	oncontextmenu={(e) => {
		e.preventDefault();
		onmenu(e);
	}}
>
	<span class="head">
		{#if settings.color}<span class="swatch" aria-hidden="true"></span>{/if}
		<span class="names">
			<button
				class="name open"
				onclick={onopen}
				disabled={!!app.connecting}
				title={here ? t('Show its overview') : t('Connect to {name}', { name })}
			>
				{entry.title}
			</button>
			{#if settings.displayName}<span class="context mono">{name}</span>{/if}
		</span>
		{#if app.warm.includes(name) && !here}<span class="warm" title={t('Still connected: switching back is instant')}></span>{/if}
		<button class="more" onclick={onmenu} title={t('Actions (right click, Shift+F10)')} aria-label={t('Actions for {name}', { name: entry.title })}>⋯</button>
	</span>
	<span class="tags">
		{#if entry.label}<span class="tag" class:prod={entry.production}>{entry.label}</span>{/if}
		{#if here}<span class="tag here">{t('Connected')}</span>{/if}
		{#if settings.readOnly}<span class="tag"><Icon name="lock" size={11} /> {t('read-only')}</span>
		{:else if settings.locked}<span class="tag"><Icon name="lock" size={11} /> {t('locked')}</span>{/if}
		{#if forwards}<span class="tag"><Icon name="forward" size={11} /> {plural(forwards, '{n} port-forward', '{n} port-forwards')}</span>{/if}
		{#if entry.manual}<span class="tag" title={t('The Clusters page checks it only when asked')}>{t('Checked when asked')}</span>{/if}
	</span>
	<span class="state">
		{#if health}<HealthIcon {health} size={11} />{:else}<Icon name="pending" size={13} />{/if}
		<span>{summaryOf(entry)}</span>
	</span>
	{#if down}
		<span class="error" title={entry.failed ?? c?.error ?? undefined}>{entry.failed ?? connectError(c?.error ?? '')}</span>
		{#if c?.problem === 'signIn'}<span class="hint">{t('Sign in again with the tool your kubeconfig uses, then check again.')}</span>{/if}
	{:else if c?.version}
		<span class="counts">
			<span title={nodes?.error ?? undefined}><small>{t('Nodes')}</small>{counted(nodes)}</span>
			<span title={pods?.error ?? undefined}><small>{t('Pods')}</small>{counted(pods)}</span>
			<span title={work?.error ?? undefined}><small>{t('Workloads')}</small>{counted(work)}</span>
		</span>
		{#if usage.length}
			<span class="meters">
				{#each usage as [label, [reserved, capacity], format] (label)}
					{@const share = percent(reserved, capacity)}
					<span class="meter-row" title={t('{reserved} of {capacity} reserved', { reserved: format(reserved), capacity: format(capacity) })}>
						<small>{label}</small>
						<span class="meter" role="meter" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(share * 100)} aria-label={label}>
							<span class="fill {meterTone(share)}" style:width="{Math.min(share, 1) * 100}%"></span>
						</span>
						<span class="mono">{Math.round(share * 100)}%</span>
					</span>
				{/each}
			</span>
		{/if}
		{#if c.namespaces?.length}<span class="hint">{t('Pods and workloads of {namespaces}, as set for this context', { namespaces: c.namespaces.join(', ') })}</span>{/if}
		{#if c.forbidden}
			<span class="note">
				{t('You may not list pods across this cluster. Set the namespaces you work in, and the counts cover those.')}
				{#if onedit}<button class="link" onclick={onedit}>{t('Context settings…')}</button>{/if}
			</span>
		{:else if c.error}<span class="note">{connectError(c.error)}</span>
		{:else if unlisted}<span class="note">{connectError(unlisted)}</span>{/if}
		<span class="meta mono" title={source ?? undefined}>{serverHost(c.server)} · {c.version} · {c.millis} ms</span>
	{/if}
	{#if category === 'notChecked' || down}
		<span class="row">
			<button class="btn small" onclick={oncheck} disabled={busy}>{busy ? t('Checking…') : category === 'notChecked' ? t('Check now') : t('Check again')}</button>
		</span>
	{/if}
	{#if source && showSource}<span class="source mono" title={source}>{fileName(source)}</span>{/if}
	{#if added && onremove}
		<span class="added">
			<small>{t('Added in Kubri')}</small>
			<button class="btn small remove" class:danger={removing} onclick={remove} onblur={() => (removing = false)}>
				{removing ? t('Remove from Kubri?') : t('Remove')}
			</button>
		</span>
	{/if}
</article>

<style>
	.cluster {
		position: relative;
		display: flex;
		flex-direction: column;
		gap: 10px;
		min-width: 0;
		padding: 14px 16px 12px;
		border: 1px solid var(--border);
		border-radius: 10px;
		background: var(--surface-1);
		color: var(--text);
		text-align: left;
	}
	.cluster:hover {
		border-color: var(--text-muted);
	}
	/* The state line says how a cluster is and the swatch by its name which context it is; the
	   border only marks the connected one. */
	.cluster.checking:not(.waiting) {
		opacity: 0.75;
	}
	.cluster.current {
		border-color: var(--accent);
		box-shadow: 0 0 0 1px var(--accent);
	}
	.head {
		display: flex;
		align-items: center;
		gap: 8px;
		min-width: 0;
	}
	.swatch {
		flex: none;
		width: 10px;
		height: 10px;
		border-radius: 50%;
		background: var(--context-color, var(--border));
	}
	.names {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-width: 0;
	}
	.name {
		padding: 0;
		border: none;
		background: none;
		color: inherit;
		text-align: left;
		font-size: 15px;
		font-weight: 650;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.context {
		font-size: 11.5px;
		color: var(--text-muted);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.warm {
		flex: none;
		width: 7px;
		height: 7px;
		border-radius: 50%;
		background: var(--ok, #2da44e);
	}
	.more {
		flex: none;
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
	@media (hover: none) and (pointer: coarse) {
		.more {
			width: 40px;
			height: 40px;
		}
	}
	.tags {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
	}
	.tags:empty {
		display: none;
	}
	.tag {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		padding: 2px 7px;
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
	.tag.here {
		background: color-mix(in srgb, var(--accent) 12%, var(--surface-1));
		color: var(--accent-strong);
	}
	.state {
		display: flex;
		align-items: baseline;
		gap: 7px;
		font-size: 13px;
		font-weight: 600;
	}
	.cluster.failed .state {
		color: var(--bad);
	}
	.cluster.warning .state {
		color: var(--warn);
	}
	.error,
	.note {
		font-size: 12px;
		color: var(--bad);
		overflow-wrap: anywhere;
	}
	.error {
		display: -webkit-box;
		-webkit-line-clamp: 3;
		line-clamp: 3;
		-webkit-box-orient: vertical;
		overflow: hidden;
	}
	.note {
		color: var(--warn);
	}
	.hint {
		font-size: 12px;
		color: var(--text-muted);
	}
	.link {
		padding: 0;
		border: none;
		background: none;
		color: var(--accent-strong);
		font: inherit;
		text-decoration: underline;
	}
	.counts {
		display: grid;
		grid-template-columns: repeat(3, 1fr);
		gap: 8px;
		font-size: 16px;
		font-weight: 650;
		font-variant-numeric: tabular-nums;
	}
	.counts span,
	.meter-row {
		display: flex;
		flex-direction: column;
		gap: 1px;
	}
	small {
		font-size: 11px;
		font-weight: 600;
		color: var(--text-muted);
	}
	.meters {
		display: flex;
		flex-direction: column;
		gap: 5px;
	}
	.meter-row {
		display: grid;
		grid-template-columns: 112px 1fr 38px;
		align-items: center;
		gap: 8px;
		font-size: 12px;
	}
	.meter-row .mono {
		text-align: right;
	}
	.meter {
		position: relative;
		height: 5px;
		border-radius: 3px;
		background: var(--surface-2);
	}
	.fill {
		position: absolute;
		inset: 0 auto 0 0;
		border-radius: 3px;
		background: var(--accent);
	}
	.fill.warn {
		background: var(--warn-mark);
	}
	.fill.bad {
		background: var(--bad);
	}
	/* The whole card opens the cluster, so the focus on its name marks the card. */
	.open:focus-visible {
		outline: none;
	}
	.cluster:has(.open:focus-visible) {
		outline: 2px solid var(--accent);
		outline-offset: 2px;
	}
	.cluster:has(.open:disabled) {
		cursor: progress;
	}
	.cluster:has(.open:not(:disabled)) {
		cursor: pointer;
	}
	.added {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 8px;
		padding-top: 8px;
		border-top: 1px solid var(--border-subtle);
	}
	.mono {
		font-family: var(--mono);
	}
	.meta,
	.source {
		font-size: 11.5px;
		color: var(--text-muted);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
