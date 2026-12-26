<!-- How CPU and memory use went on the overview. -->
<script lang="ts">
	import type { Utilization } from '../api';
	import { memoryText } from '../format';
	import { fill, type Sample } from '../pulse';
	import { t } from '../i18n';
	import Sparkline from './Sparkline.svelte';

	interface Props {
		cpu: Utilization;
		memory: Utilization;
		cpuTrend: Sample[];
		memoryTrend: Sample[];
		formatCpu: (value: number) => string;
		namespace: string | null;
		now: number;
		/** The time the charts cover when Prometheus gave the history. */
		window: number | undefined;
	}

	let { cpu, memory, cpuTrend, memoryTrend, formatCpu, namespace, now, window }: Props = $props();
</script>

<section class="card" aria-labelledby="trend-title">
	<div class="card-head">
		<h2 id="trend-title">{t('Usage trend')}</h2>
		<span class="muted">{namespace ? t('This namespace') : t('Cluster-wide')}</span>
	</div>
	{#if cpuTrend.length < 2 && memoryTrend.length < 2 && (fill(cpu) || fill(memory))}
		<!-- One line until there is a trend to draw, not two empty charts. -->
		<p class="trend-wait" role="status"><span class="loader" aria-hidden="true"></span>{t('The trend appears after a few updates.')}</p>
	{:else}
		<div class="trends">
			{@render trend('CPU', cpu, cpuTrend, formatCpu)}
			{@render trend(t('Memory'), memory, memoryTrend, memoryText)}
		</div>
	{/if}
	<p class="note">
		{window ? t('The last hour from Prometheus, measured use.') : t('Kept for this session; Kubri stores no history.')}
	</p>
</section>

{#snippet trend(label: string, u: Utilization, history: Sample[], format: (v: number) => string)}
	{@const level = fill(u)}
	<div class="trend">
		<span class="trend-label">
			{label}
			{#if level && u.capacity}
				<strong>{format(level.measured ? (u.used ?? 0) : (u.requested ?? 0))}</strong>
				<span class="muted">/ {format(u.capacity)}</span>
			{/if}
		</span>
		{#if level}
			<Sparkline samples={history} {format} label="{label} {level.measured ? t('used') : t('requested')}" {now} {window} />
		{:else}
			<span class="muted">{t('Not available')}</span>
		{/if}
	</div>
{/snippet}

<style>
	section {
		display: flex;
		flex-direction: column;
		min-height: 0;
		min-width: 0;
	}
	/* Lines left and above each tile; the box clips those of the first column and row. */
	/* The callout below sits outside the tile, so the tile's focus ring does not cross it. */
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
	h2 {
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 0;
		font-size: 16px;
		letter-spacing: -0.01em;
	}
	.trend-wait {
		display: flex;
		align-items: center;
		gap: 10px;
		margin: 4px 0;
		color: var(--text-muted);
		font-size: 12.5px;
	}
	.loader {
		position: relative;
		width: 48px;
		height: 4px;
		overflow: hidden;
		border-radius: 2px;
		background: var(--surface-2);
	}
	.loader::after {
		content: '';
		position: absolute;
		inset: 0;
		width: 40%;
		border-radius: 2px;
		background: var(--accent);
		animation: slide 1.4s ease-in-out infinite;
	}
	@keyframes slide {
		from {
			transform: translateX(-100%);
		}
		to {
			transform: translateX(250%);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.loader::after {
			animation: none;
		}
	}
	.trends {
		display: grid;
		gap: 14px;
		padding: 0 20px;
	}
	.trend {
		display: grid;
		gap: 4px;
	}
	.trend-label {
		display: flex;
		align-items: baseline;
		gap: 6px;
		font-size: 12px;
		color: var(--text-muted);
	}
	.trend-label strong {
		margin-left: auto;
		color: var(--text);
		font-size: 14px;
	}
	.note {
		margin: 12px 20px 16px;
		font-size: 11.5px;
		color: var(--text-muted);
	}
	.muted {
		color: var(--text-muted);
		font-size: 12px;
	}
	/* Text a step bigger on a touch screen, and links a finger can hit. */
	@media (hover: none) and (pointer: coarse) {
		.trend-label,
		.muted {
			font-size: 13px;
		}
		.note {
			font-size: 12.5px;
		}
		h2 {
			font-size: 17px;
		}
	}
</style>
