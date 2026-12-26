<!-- What needs attention on the overview: what fails now, one entry per workload. -->
<script lang="ts">
	import type { ObjectRef } from '../api';
	import { app } from '../state.svelte';
	import { age } from '../format';
	import { lastLogLine } from '../lastlog';
	import type { AttentionItem } from '../pulse';
	import { plural, t } from '../i18n';
	import Icon from './Icon.svelte';

	interface Props {
		items: AttentionItem[];
		/** Why warnings could not be read. */
		eventsError: string | null;
		namespace: string | null;
		now: number;
		onopen: (object: ObjectRef) => void;
		onall: () => void;
	}

	let { items, eventsError, namespace, now, onopen, onall }: Props = $props();

	/** The last words of containers that keep restarting, by pod and container. */
	let lastLines = $state<Record<string, string | null>>({});
	// eslint-disable-next-line svelte/prefer-svelte-reactivity -- nothing is drawn from it
	const asked = new Set<string>();
	const logKey = (log: NonNullable<AttentionItem['log']>) =>
		`${app.cluster?.context}/${log.pod.namespace}/${log.pod.name}/${log.container}`;
	$effect(() => {
		for (const { log } of items) {
			if (!log || asked.has(logKey(log))) continue;
			const key = logKey(log);
			asked.add(key);
			void lastLogLine({ ...log.pod, context: app.cluster?.context }, log.container).then((line) => {
				if (line) lastLines[key] = line;
			});
		}
	});
</script>

<section class="card" aria-labelledby="attention-title">
	<div class="card-head">
		<div>
			<h2 id="attention-title">{t('Needs attention')} <span class="n">{items.length}</span></h2>
			<p>{t('What fails now, and warnings of the last hour, one entry per workload.')}</p>
		</div>
		<button class="link" onclick={onall}>
			{t('All events')} <Icon name="arrow" size={15} />
		</button>
	</div>
	{#if eventsError}
		<p class="empty">{t('Warnings are not available: {error}', { error: eventsError })}</p>
	{/if}
	{#if items.length === 0}
		<p class="empty"><Icon name="ok" size={16} /> {namespace ? t('Nothing needs a look in namespace {name}.', { name: namespace }) : t('Nothing needs a look in all namespaces.')}</p>
	{:else}
		{#each items as item (item.key)}
			{@const when = item.event ? age(item.event.lastSeen, app.snapshot?.taken ?? now) : null}
			{@const line = item.log ? lastLines[logKey(item.log)] : null}
			<button class="signal" onclick={() => onopen(item.target)}>
				<span class="mark {item.severity}"
					><Icon name={item.severity === 'critical' ? 'critical' : 'warning'} /></span
				>
				<span class="copy">
					<span class="headline">
						<strong>{item.title}</strong>
						<span class="tag {item.severity === 'critical' ? 'bad' : 'warn'}">
							{item.severity === 'critical' ? t('Critical') : t('Warning')}
						</span>
					</span>
					{#if item.message}
						<span class="message" title={item.detail}>{item.message}</span>
					{/if}
					{#if line}
						<span class="last-log" title={t('From the log of the run that ended')}
							>{t('Last log line:')} <code>{line}</code></span
						>
					{/if}
					<span class="where">
						<span><code>{item.kind}</code>{item.namespace ? ` · ${item.namespace}` : ''}</span>
						{#if item.affected && item.kind !== 'Pod'}
							<span title={item.pods.map((o) => o.name).join('\n')}
								>{plural(item.affected, '{n} pod affected', '{n} pods affected')}</span
							>
						{/if}
						{#if item.event}
							<span title={t('{n} warnings since they began', { n: item.count })}
								>{when ? t('{age} ago', { age: when }) : t('just now')}</span
							>
						{/if}
					</span>
				</span>
				<span class="go">{t('Investigate')} <Icon name="arrow" size={15} /></span>
			</button>
		{/each}
	{/if}
</section>

<style>
	section {
		display: flex;
		flex-direction: column;
		min-height: 0;
		min-width: 0;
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
	.signal {
		display: flex;
		align-items: flex-start;
		gap: 14px;
		width: 100%;
		padding: 16px 20px;
		border: none;
		border-top: 1px solid var(--border);
		background: none;
		text-align: left;
	}
	.signal:hover {
		background: color-mix(in srgb, var(--surface-2) 50%, transparent);
	}
	.mark {
		display: grid;
		place-items: center;
		width: 30px;
		height: 30px;
		flex: none;
		border-radius: 7px;
	}
	.mark.critical {
		background: color-mix(in srgb, var(--bad) 12%, var(--surface-1));
		color: var(--bad);
	}
	.mark.warning {
		background: color-mix(in srgb, var(--warn) 15%, var(--surface-1));
		color: var(--warn);
	}
	.copy {
		display: grid;
		gap: 5px;
		flex: 1;
		min-width: 0;
	}
	.headline {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
	}
	.message {
		font-size: 12.5px;
		color: var(--text-muted);
		overflow-wrap: anywhere;
	}
	.where {
		display: flex;
		flex-wrap: wrap;
		gap: 4px 12px;
		font-size: 11.5px;
		color: var(--text-muted);
	}
	.last-log {
		font-size: 12px;
		color: var(--text-muted);
		overflow-wrap: anywhere;
	}
	.last-log code {
		font-family: var(--mono);
		font-size: 11.5px;
		color: var(--text);
	}
	.where code {
		font-family: var(--mono);
		color: var(--text);
		overflow-wrap: anywhere;
	}
	.go {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		align-self: center;
		color: var(--accent-strong);
		font-size: 12px;
		font-weight: 600;
		white-space: nowrap;
	}
	.bad {
		color: var(--bad);
	}
	.warn {
		color: var(--warn);
	}
	@media (max-width: 720px) {
		.go {
			display: none;
		}
	}
	/* Text a step bigger on a touch screen, and links a finger can hit. */
	@media (hover: none) and (pointer: coarse) {
		.link,
		.empty,
		.message {
			font-size: 13.5px;
		}
		.card-head p,
		.last-log {
			font-size: 13px;
		}
		.where {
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
