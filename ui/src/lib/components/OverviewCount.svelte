<!-- A tile of the overview: how many pods, nodes or workloads are healthy. -->
<script lang="ts">
	import type { KindPulse } from '../api';
	import { t } from '../i18n';
	import Icon from './Icon.svelte';

	interface Props {
		label: string;
		icon: 'pod' | 'node' | 'deployment';
		/** Missing where the kind is not listed. */
		kind: Pick<KindPulse, 'ok' | 'warning' | 'failed' | 'total' | 'error'> | null | undefined;
		scope: string;
		/** Its place among the tiles the arrow keys move between, and whether they are on it. */
		index: number;
		marked: boolean;
		onopen: () => void;
	}

	let { label, icon, kind, scope, index, marked, onopen }: Props = $props();
</script>

<button class="kpi" class:cursor={marked} data-tile={index} onclick={onopen}>
	<span class="kpi-label">{label}<Icon name={icon} /></span>
	{#if !kind}
		<span class="denied">{t('Not shown')}</span>
		<span class="kpi-note">{icon === 'node' ? t('Nodes show for all namespaces') : t('Not listed')}</span>
	{:else if kind.error}
		<span class="denied" title={kind.error}>{t('No access')}</span>
		<span class="kpi-note">{scope}</span>
	{:else}
		<span class="kpi-value">{kind.ok}<small> / {kind.total}</small></span>
		<span class="kpi-note">
			{kind.warning || kind.failed
				? [kind.warning && t('{n} warning', { n: kind.warning }), kind.failed && t('{n} failing', { n: kind.failed })]
						.filter(Boolean)
						.join(' · ')
				: kind.total
					? `${scope} · ${t('all healthy')}`
					: `${scope} · ${t('none')}`}
		</span>
		<span class="bar" aria-hidden="true">
			{#each [['ok', kind.ok], ['warning', kind.warning], ['failed', kind.failed]] as [health, count] (health)}
				{#if Number(count) > 0}<span class="segment {health}" style:flex-grow={count}></span>{/if}
			{/each}
		</span>
	{/if}
</button>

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
	.health {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		font-size: 12.5px;
		color: var(--text-muted);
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
	.kpi {
		--tone: var(--accent);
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
	.warn {
		color: var(--warn);
	}
	@media (max-width: 720px) {
		.kpi {
			padding: 14px;
		}
		.kpi-value {
			font-size: 24px;
		}
	}
	/* Text a step bigger on a touch screen, and links a finger can hit. */
	@media (hover: none) and (pointer: coarse) {
		.kpi-label,
		.health {
			font-size: 13.5px;
		}
		.kpi-note {
			font-size: 12.5px;
		}
	}
</style>
