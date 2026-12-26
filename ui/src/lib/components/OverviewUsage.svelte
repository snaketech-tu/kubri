<!-- A tile of the overview: how much CPU or memory is reserved, used and free. -->
<script lang="ts">
	import type { Utilization, WaitingPod } from '../api';
	import { app } from '../state.svelte';
	import { meterTone, room } from '../pulse';
	import { t } from '../i18n';
	import Icon from './Icon.svelte';

	interface Props {
		label: string;
		resource: 'cpu' | 'memory';
		usage: Utilization;
		/** Pods that wait for a node. */
		waiting: WaitingPod[];
		format: (value: number) => string;
		/** Its place among the tiles the arrow keys move between, and whether they are on it. */
		index: number;
		marked: boolean;
		onopen: () => void;
		onwaiting: (waiting: WaitingPod[]) => void;
	}

	let { label, resource, usage, waiting, format, index, marked, onopen, onwaiting }: Props = $props();

	const namespace = $derived(app.namespace || null);
	const r = $derived(room(usage));
	const blocked = $derived(waiting.filter((w) => w[resource] > 0));
	const tone = $derived(`tone-${r ? (r.short ? 'bad' : meterTone(r.value)) : 'accent'}`);

	const percent = (value: number) => `${Math.round(value * 100)}%`;

	/** The waiting pods, one per line, for the tooltip. */
	const waitingTitle = $derived(
		[
			t('Waiting for a node:'),
			...blocked.map((w) => `${w.object.namespace ? `${w.object.namespace}/` : ''}${w.object.name}: ${format(w[resource])}`)
		].join('\n')
	);
</script>

<!-- The callout of pods that cannot start opens them, so it sits beside the tile, not in it. -->
<button
	class="kpi"
	class:cursor={marked}
	class:noted={r?.short && blocked.length}
	data-tile={index}
	onclick={onopen}
	title={r?.reserved != null
		? t('Reserved is what running pods ask for: the scheduler sets it aside, used or not. A new pod starts only where enough is left.')
		: namespace
			? t('Open pods')
			: t('Open nodes')}
>
	<span class="kpi-label">{label}<Icon name={resource === 'cpu' ? 'benchmark' : 'volume'} /></span>
	{#if r}
		<span class="kpi-value">{Math.round(r.value * 100)}<small>% {r.reserved !== null ? t('reserved') : t('used')}</small></span>
		<span
			class="meter {tone}"
			role="meter"
			aria-valuemin="0"
			aria-valuemax="100"
			aria-valuenow={Math.round(r.value * 100)}
			aria-label="{label} {r.reserved !== null ? t('reserved') : t('used')}"
		>
			{#if r.namespace && r.reserved !== null}
				<span class="fill mine split" style:width={percent(Math.min(r.namespace.reserved / r.capacity, 1))}></span>
				<span
					class="fill others split"
					style:left={percent(Math.min(r.namespace.reserved / r.capacity, 1))}
					style:width={percent(Math.max(0, Math.min((r.reserved - r.namespace.reserved) / r.capacity, 1 - r.namespace.reserved / r.capacity)))}
				></span>
			{:else}
				<span class="fill mine" style:width={percent(Math.min(r.value, 1))}></span>
			{/if}
			{#if r.reserved !== null && r.used !== null}
				<span class="in-use" style:left={percent(Math.min(r.used / r.capacity, 1))} title={t('In use')}></span>
			{/if}
		</span>
		{#if r.reserved === null}
			<span class="kpi-note">{t('{used} used of {capacity}', { used: format(r.used ?? 0), capacity: format(r.capacity) })}</span>
		{:else if r.partial}
			<span class="kpi-note">{t('{reserved} of {capacity} reserved', { reserved: format(r.reserved), capacity: format(r.capacity) })}</span>
			<span class="kpi-note">
				{namespace
					? t('Counts only namespace {name}: you may not list pods in other namespaces', { name: namespace })
					: t("Counts only the namespaces in this context's settings: you may not list pods in all namespaces")}
			</span>
		{:else}
			<span class="legend-list {tone}">
				{#if r.namespace && namespace}
					<span class="legend">
						<span class="swatch mine" aria-hidden="true"></span>
						<span>
							{r.namespace.used !== null
								? t('{name}: {reserved} reserved, {used} in use', { name: namespace, reserved: format(r.namespace.reserved), used: format(r.namespace.used) })
								: t('{name}: {reserved} reserved', { name: namespace, reserved: format(r.namespace.reserved) })}
						</span>
					</span>
					<span class="legend">
						<span class="swatch others" aria-hidden="true"></span>
						<span>{t('Other namespaces: {reserved} reserved', { reserved: format(Math.max(0, r.reserved - r.namespace.reserved)) })}</span>
					</span>
				{:else}
					<span class="legend">
						<span class="swatch mine" aria-hidden="true"></span>
						<span>{t('Reserved: {amount}', { amount: format(r.reserved) })}</span>
					</span>
				{/if}
				{#if r.free !== null}
					<span class="legend room">
						<span class="swatch free" aria-hidden="true"></span>
						<span>{t('Free: {free} of {capacity}', { free: format(r.free), capacity: format(r.capacity) })}</span>
					</span>
				{/if}
				<span class="legend">
					<span class="swatch tick" aria-hidden="true"></span>
					<span>{r.used !== null ? t('In use right now: {used}', { used: format(r.used) }) : t('Use not measured: no metrics-server')}</span>
				</span>
			</span>
		{/if}
	{:else}
		<span class="denied">{t('Not available')}</span>
		<span class="kpi-note">{usage.used === null ? t('Needs access to nodes and metrics-server') : t('Needs access to nodes')}</span>
	{/if}
</button>
{#if r?.short && blocked.length}
	<button class="kpi-note short" title={waitingTitle} onclick={() => onwaiting(blocked)}>
		<Icon name="warning" size={13} />
		{blocked.length === 1
			? t('{name} cannot start: it asks for {amount}', { name: blocked[0].object.name, amount: format(blocked[0][resource]) })
			: t('{n} pods cannot start: they ask for {amount}', { n: blocked.length, amount: format(r.waiting) })}
	</button>
{/if}

<style>
	.kpi {
		display: flex;
		flex-direction: column;
		gap: 6px;
		min-width: 0;
		padding: 18px 20px;
		border: none;
		background: none;
		text-align: left;
	}
	.kpi {
		flex: 1;
	}
	.kpi:hover {
		background: color-mix(in srgb, var(--surface-2) 50%, transparent);
	}
	.kpi.cursor,
	.kpi:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: -2px;
	}
	.kpi-label {
		display: flex;
		justify-content: space-between;
		font-size: 12.5px;
		color: var(--text-muted);
	}
	.kpi-value {
		font-size: 30px;
		font-weight: 600;
		line-height: 1.1;
		letter-spacing: -0.02em;
	}
	.kpi-value small {
		font-size: 17px;
		font-weight: 400;
		color: var(--text-muted);
	}
	/* The callout below sits outside the tile, so the tile's focus ring does not cross it. */
	.kpi.noted {
		padding-bottom: 8px;
	}
	.kpi-note.short {
		display: flex;
		gap: 5px;
		align-items: flex-start;
		margin: 0 20px 16px;
		padding: 0;
		border: none;
		background: none;
		color: var(--bad);
		text-align: left;
	}
	.kpi-note.short:hover {
		text-decoration: underline;
	}
	.kpi-note.short:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: 2px;
	}
	.kpi-note.short :global(svg) {
		flex: none;
		margin-top: 1px;
	}
	.kpi-note {
		min-height: 1.4em;
		font-size: 11.5px;
		color: var(--text-muted);
		overflow-wrap: anywhere;
	}
	.denied {
		font-size: 17px;
		font-weight: 600;
		color: var(--text-muted);
	}
	.meter {
		position: relative;
		height: 6px;
		margin: 2px 0 4px;
		border-radius: 3px;
		background: var(--surface-2);
	}
	.kpi {
		--tone: var(--accent);
	}
	.tone-warn {
		--tone: var(--warn-mark);
	}
	.tone-bad {
		--tone: var(--bad);
	}
	.fill {
		position: absolute;
		inset: 0 auto 0 0;
		border-radius: 3px;
	}
	.fill.mine {
		background: var(--tone);
	}
	.fill.mine.split {
		border-radius: 3px 0 0 3px;
	}
	.fill.others {
		border-radius: 0 3px 3px 0;
		background: color-mix(in srgb, var(--tone) 40%, var(--surface-2));
	}
	.in-use {
		position: absolute;
		top: -3px;
		bottom: -3px;
		width: 2px;
		margin-left: -1px;
		background: var(--text);
	}
	.legend-list {
		display: flex;
		flex-direction: column;
		gap: 3px;
	}
	.legend {
		display: flex;
		gap: 7px;
		align-items: baseline;
		font-size: 11.5px;
		color: var(--text-muted);
		overflow-wrap: anywhere;
	}
	.legend.room {
		font-size: 12.5px;
		font-weight: 500;
		color: var(--text);
	}
	.swatch {
		flex: none;
		position: relative;
		top: 1px;
		width: 10px;
		height: 8px;
		border-radius: 2px;
	}
	.swatch.mine {
		background: var(--tone);
	}
	.swatch.others {
		background: color-mix(in srgb, var(--tone) 40%, var(--surface-2));
	}
	.swatch.free {
		background: var(--surface-2);
		box-shadow: inset 0 0 0 1px var(--border);
	}
	.swatch.tick {
		background: linear-gradient(var(--text), var(--text)) center / 2px 100% no-repeat;
	}
	.warn {
		color: var(--warn);
	}
	@media (max-width: 720px) {
		.kpi {
			padding: 14px;
		}
		.kpi.noted {
			padding-bottom: 6px;
		}
		.kpi-note.short {
			margin: 0 14px 14px;
		}
		.kpi-value {
			font-size: 24px;
		}
	}
	/* Text a step bigger on a touch screen, and links a finger can hit. */
	@media (hover: none) and (pointer: coarse) {
		.kpi-label,
		.legend.room {
			font-size: 13.5px;
		}
		.kpi-note,
		.legend {
			font-size: 12.5px;
		}
		.kpi-note.short {
			align-items: center;
			min-height: 36px;
		}
	}
</style>
