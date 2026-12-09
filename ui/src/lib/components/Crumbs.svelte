<script lang="ts" module>
	/** A breadcrumb step; one with `onclick` leads to that place. */
	export type Crumb = string | { label: string; onclick: () => void; title?: string };
</script>

<script lang="ts">
	import { app } from '../state.svelte';
	import { t } from '../i18n';
	import Icon from './Icon.svelte';

	let {
		crumbs,
		prefix = 'namespace'
	}: {
		crumbs: Crumb[];
		/**
		 * Where the page sits: in the context and its namespace (`namespace`, `context`), which the
		 * header's pickers show and the path leaves out; among cluster-wide objects (`cluster`),
		 * which the path says, as the namespace picker does not apply; or across contexts (`none`).
		 */
		prefix?: 'namespace' | 'cluster' | 'context' | 'none';
	} = $props();

	const trail = $derived<Crumb[]>(prefix === 'cluster' && app.cluster ? [t('cluster-wide'), ...crumbs] : crumbs);
	/** A path of one step, which is not a link, only repeats the page's title; then there is none. */
	const shown = $derived(prefix === 'none' || trail.length > 1 || typeof trail[0] !== 'string');
</script>

{#if shown}
	<nav class="crumbs" aria-label={t('Breadcrumb')}>
		{#each trail as crumb, i (i)}
			{#if i}<Icon name="next" size={12} />{/if}
			{#if typeof crumb === 'string'}
				<span aria-current={i === trail.length - 1 ? 'page' : undefined}>{crumb}</span>
			{:else}
				<button onclick={crumb.onclick} title={crumb.title}>{crumb.label}</button>
			{/if}
		{/each}
	</nav>
{/if}

<style>
	.crumbs {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 6px;
		margin-bottom: 6px;
		font-size: 12px;
		color: var(--text-muted);
	}
	.crumbs button {
		padding: 0;
		border: none;
		background: none;
		color: inherit;
		font-size: inherit;
	}
	.crumbs button:hover {
		color: var(--accent-strong);
		text-decoration: underline;
	}
	/* Taller to tap, without a gap that would push the page down. */
	@media (hover: none) and (pointer: coarse) {
		.crumbs {
			margin-bottom: 0;
			font-size: 14px;
		}
		.crumbs button {
			min-height: 32px;
		}
	}
</style>
