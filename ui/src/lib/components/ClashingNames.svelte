<script lang="ts">
	import { t } from '../i18n';
	import type { KubeconfigFile } from '../api';
	import { clashGroups } from '../context-names';
	import { app } from '../state.svelte';

	let { files }: { files: KubeconfigFile[] } = $props();

	const groups = $derived(clashGroups(files));

	function save(context: string, value: string) {
		const settings = app.prefs.contextSettingsOf(context);
		const displayName = value.trim();
		if (displayName !== settings.displayName) void app.prefs.setContextSettings(context, { ...settings, displayName });
	}
</script>

{#if groups.length}
	<section class="clashes" aria-labelledby="clashes-title">
		<h3 id="clashes-title">{t('Same name in several files')}</h3>
		<p>{t('Kubri tells these contexts apart by the names in the first column. Give each a display name to show it by in Kubri; kubectl and plugins keep using the names.')}</p>
		{#each groups as group (group.name)}
			<ul>
				{#each group.contexts as context (context.name)}
					<li>
						<code>{context.name}</code>
						<span class="path" title={context.path ?? ''}>{context.path ?? t('Added in Kubri')}</span>
						<input
							value={app.prefs.contextSettingsOf(context.name).displayName}
							placeholder={t('Display name')}
							aria-label={t('Display name of {name}', { name: context.name })}
							onchange={(e) => save(context.name, e.currentTarget.value)}
							spellcheck="false"
						/>
					</li>
				{/each}
			</ul>
		{/each}
	</section>
{/if}

<style>
	.clashes {
		margin: 0 0 14px;
	}
	h3 {
		margin: 0 0 4px;
		font-size: 14px;
	}
	p {
		margin: 0 0 8px;
		color: var(--text-muted);
		font-size: 12px;
	}
	ul {
		display: grid;
		gap: 4px;
		margin: 0 0 8px;
		padding: 8px 10px;
		border: 1px solid var(--border);
		border-radius: 8px;
		list-style: none;
	}
	li {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 4px 8px;
		min-width: 0;
		font-size: 13px;
	}
	code {
		flex: none;
		font-family: var(--mono);
		font-size: 12px;
	}
	.path {
		flex: 1 1 120px;
		min-width: 0;
		overflow: hidden;
		color: var(--text-muted);
		font-family: var(--mono);
		font-size: 12px;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	input {
		flex: 0 1 200px;
		min-width: 120px;
	}
</style>
