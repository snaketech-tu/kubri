<script lang="ts">
	import { forwardLink, forwardPort, openForward, stopPortForward } from '../actions';
	import type { KubeObject, ObjectRef } from '../api';
	import { forwardsTo, hostPort, portRows, portScheme } from '../forward-url';
	import { t } from '../i18n';
	import { forwardablePorts } from '../pods';
	import { app } from '../state.svelte';
	import Icon from './Icon.svelte';

	let { object, target }: { object: KubeObject; target: ObjectRef } = $props();

	const declared = $derived(forwardablePorts(object));
	const running = $derived(forwardsTo(app.forwards, app.cluster?.context, target));
	const rows = $derived(portRows(declared, running));
	/** Ports being started, so a second click waits for the first. */
	let starting = $state<number[]>([]);

	async function start(port: number) {
		if (starting.includes(port)) return;
		starting = [...starting, port];
		try {
			await forwardPort(target, port, portScheme(declared, port));
		} finally {
			starting = starting.filter((p) => p !== port);
		}
	}
</script>

{#if rows.length}
	<section class="ports" aria-label={t('Ports')}>
		<h3><Icon name="forward" size={14} />{t('Ports')}</h3>
		<ul>
			{#each rows as row (row.port)}
				<li>
					<span class="port mono">{row.port}</span>
					{#if row.declared?.name}<span class="name mono">{row.declared.name}</span>{/if}
					<span class="actions">
						{#each row.running as f (f.id)}
							{@const link = forwardLink(f)}
							<button
								class="pill mono"
								class:failing={!!f.error}
								onclick={() => openForward(f)}
								title={f.error ?? (link.web ? t('Open {url} in the browser', { url: link.url }) : t('Copy {url}', { url: link.url }))}
							>
								{hostPort(f.address, f.localPort)}
							</button>
							<button class="btn small danger" onclick={() => stopPortForward(f.id)} aria-label={t('Stop the forward on {port}', { port: f.localPort })}>
								{t('Stop')}
							</button>
						{:else}
							<button
								class="btn small"
								onclick={() => start(row.port)}
								disabled={starting.includes(row.port)}
								title={t('Forward a local port to port {port}', { port: row.port })}
							>
								{starting.includes(row.port) ? t('Starting…') : t('Port-forward')}
							</button>
						{/each}
					</span>
				</li>
			{/each}
		</ul>
	</section>
{/if}

<style>
	.ports {
		padding: 16px 20px 0;
	}
	h3 {
		display: flex;
		align-items: center;
		gap: 6px;
		margin: 0 0 8px;
		font-size: 11px;
		font-weight: 600;
		letter-spacing: 0.06em;
		text-transform: uppercase;
		color: var(--text-muted);
	}
	ul {
		display: grid;
		gap: 6px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 6px 10px;
		font-size: 13px;
	}
	.mono {
		font-family: var(--mono);
	}
	.port {
		min-width: 48px;
		font-weight: 600;
		font-variant-numeric: tabular-nums;
	}
	.name {
		color: var(--text-muted);
		font-size: 12px;
	}
	.actions {
		display: inline-flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 6px;
		margin-left: auto;
	}
	.pill {
		padding: 2px 10px;
		border: 1px solid color-mix(in srgb, var(--ok) 40%, var(--border));
		border-radius: 999px;
		background: color-mix(in srgb, var(--ok) 10%, var(--surface-1));
		color: var(--ok);
		font-size: 12px;
		font-weight: 600;
		cursor: pointer;
	}
	.pill:hover,
	.pill:focus-visible {
		background: color-mix(in srgb, var(--ok) 18%, var(--surface-1));
	}
	.pill.failing {
		border-color: color-mix(in srgb, var(--bad) 45%, var(--border));
		background: color-mix(in srgb, var(--bad) 10%, var(--surface-1));
		color: var(--bad);
	}
	.pill.failing:hover,
	.pill.failing:focus-visible {
		background: color-mix(in srgb, var(--bad) 18%, var(--surface-1));
	}
</style>
