<script lang="ts">
	import { t } from '../i18n';
	import Phrase from './Phrase.svelte';
</script>

<p class="lead">{t('Everything you chose here can be changed in the settings at any time.')}</p>
<ul>
	<li><Phrase text={t('Press {palette} or {colon} to find a kind, a namespace, a context or an action.')} kbd={{ palette: 'Ctrl+K', colon: ':' }} /></li>
	<li><Phrase text={t('Press {key} for every key, and to open this setup again.')} kbd={{ key: '?' }} /></li>
	<li><Phrase text={t('Your AI agents ask in this window before they change anything.')} /></li>
</ul>

<style>
	.lead {
		margin: 0 0 16px;
		color: var(--text-muted);
	}
	ul {
		display: flex;
		flex-direction: column;
		gap: 10px;
		margin: 0;
		padding-left: 18px;
	}
</style>
