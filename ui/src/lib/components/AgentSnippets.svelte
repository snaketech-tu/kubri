<script lang="ts">
	import { shownToken, type AgentSnippet } from '../agents';
	import { errorMessage } from '../format';
	import { t } from '../i18n';
	import { app } from '../state.svelte';

	let {
		snippets,
		token = null,
		showToken = false
	}: {
		snippets: AgentSnippet[];
		/** Hidden in what is shown, unless `showToken`; copies always carry it. */
		token?: string | null;
		showToken?: boolean;
	} = $props();

	function copy(snippet: AgentSnippet) {
		navigator.clipboard.writeText(snippet.text).then(
			() => app.toast(snippet.json ? t('Copied the configuration') : t('Copied the command')),
			(err: unknown) => app.toast(errorMessage(err), 'bad')
		);
	}

	function display(snippet: AgentSnippet) {
		return token ? snippet.text.replaceAll(token, shownToken(token, showToken)) : snippet.text;
	}
</script>

{#each snippets as snippet (snippet.client)}
	<div class="snippet">
		<div class="snippet-head">
			<span>{snippet.client}</span>
			<button class="small" onclick={() => copy(snippet)}>{t('Copy')}</button>
		</div>
		<pre>{display(snippet)}</pre>
	</div>
{/each}

<style>
	.snippet {
		margin: 0 0 12px;
		border: 1px solid var(--border);
		border-radius: 8px;
		overflow: hidden;
	}
	.snippet-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		padding: 5px 10px;
		background: var(--surface-2);
		font-size: 12px;
		color: var(--text-muted);
	}
	pre {
		margin: 0;
		padding: 8px 12px;
		overflow: auto;
		font-family: var(--mono);
		font-size: 12px;
		line-height: 1.5;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	button.small {
		padding: 2px 8px;
		border: 1px solid var(--border);
		border-radius: 6px;
		background: var(--surface-1);
		font-size: 12px;
	}
</style>
