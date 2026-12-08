<script lang="ts">
	import { agentLogo, initials } from '../agent-logos';
	import type { AgentApp } from '../api';

	/** An agent app's logo, or its initials where Kubri shows no logo for it. */
	let { app, name, size = 30 }: { app: AgentApp; name: string; size?: number } = $props();
	const logo = $derived(agentLogo(app));
</script>

<span class="tile" style:width="{size}px" style:height="{size}px" aria-hidden="true">
	{#if logo?.mono}
		<span class="mono" style:mask-image={`url("${logo.src}")`} style:-webkit-mask-image={`url("${logo.src}")`}></span>
	{:else if logo}
		<img src={logo.src} alt="" />
	{:else}
		{initials(name)}
	{/if}
</span>

<style>
	.tile {
		display: inline-grid;
		flex: none;
		place-items: center;
		border-radius: 8px;
		background: var(--surface-2);
		font-size: 12px;
		font-weight: 600;
	}
	img,
	.mono {
		width: 64%;
		height: 64%;
	}
	.mono {
		background: currentColor;
		mask-position: center;
		mask-repeat: no-repeat;
		mask-size: contain;
	}
</style>
