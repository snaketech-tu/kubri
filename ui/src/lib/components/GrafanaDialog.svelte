<script lang="ts">
	import { lightDismiss } from '../dismiss';
	import { untrack } from 'svelte';
	import { app, type Dialog } from '../state.svelte';
	import { t } from '../i18n';
	import type { IntegrationSettings } from '../api';
	import { dashboardTitle, formatValues, parseValues } from '../dashboard-settings';
	import DashboardList from './DashboardList.svelte';

	let { dialog }: { dialog: Extract<Dialog, { kind: 'grafana' }> } = $props();
	// Read once: the dialog closes by clearing it.
	const { target } = untrack(() => dialog);

	let box = $state<HTMLDialogElement>();

	// Dashboards and fixed values are kept per context, in its settings.
	const context = target.context ?? app.cluster?.context ?? null;
	const settings = $derived(app.prefs.contextSettingsOf(context));
	const pasted = $derived(settings.integrations.dashboards ?? []);
	let address = $state('');
	let values = $state(untrack(() => formatValues(app.prefs.contextSettingsOf(context).integrations.grafanaVariables)));
	// Lists the dashboards again after a change.
	let version = $state(0);

	$effect(() => {
		const previous = document.activeElement as HTMLElement | null;
		box?.showModal();
		return () => previous?.focus();
	});

	function close() {
		app.dialog = null;
	}

	async function save(change: Partial<IntegrationSettings>): Promise<boolean> {
		if (!context) return false;
		const saved = await app.prefs.setContextSettings(context, {
			...settings,
			integrations: { ...settings.integrations, ...change }
		});
		if (saved) version++;
		return saved;
	}

	async function add(event: SubmitEvent) {
		event.preventDefault();
		const pasting = address.trim();
		if (pasting && (await save({ dashboards: [...pasted, pasting] }))) address = '';
	}

	function setUp() {
		close();
		app.showIntegrations('grafana');
	}
</script>

<dialog
	{@attach lightDismiss}
	class="dialog"
	aria-label={t('Grafana for {name}', { name: target.name })}
	bind:this={box}
	oncancel={(e) => {
		e.preventDefault();
		close();
	}}
>
	<h2>{t('Grafana for {name}', { name: target.name })}</h2>
	{#key version}
		<DashboardList
			{target}
			title={t('Open in Grafana')}
			empty={t('Grafana has nothing for this object.')}
		/>
	{/key}
	{#if context}
		<details class="own">
			<summary>{t('Dashboards Kubri cannot find')}</summary>
			<p class="muted">
				{t('Paste the address of a dashboard from Grafana, with its variables set. Kubri lists it for every object whose namespace, pod, workload or node it fills in.')}
			</p>
			<form class="row" onsubmit={add}>
				<input
					bind:value={address}
					aria-label={t('Dashboard address')}
					placeholder="https://grafana.example.com/d/…"
					autocomplete="off"
				/>
				<button class="secondary" type="submit" disabled={!address.trim()}>{t('Add')}</button>
			</form>
			{#if pasted.length}
				<ul>
					{#each pasted as given (given)}
						<li>
							<span title={given}>{dashboardTitle(given)}</span>
							<button
								class="secondary"
								onclick={() => save({ dashboards: pasted.filter((d) => d !== given) })}
								aria-label={t('Remove {title}', { title: dashboardTitle(given) })}>{t('Remove')}</button
							>
						</li>
					{/each}
				</ul>
			{/if}
			<label class="fixed">
				<span>{t('Fixed values')}</span>
				<input
					bind:value={values}
					placeholder="cluster=prod-eu"
					autocomplete="off"
					onchange={() => save({ grafanaVariables: parseValues(values) })}
				/>
			</label>
			<p class="muted">
				{t('Values every dashboard of this context gets for the variables it has, such as the cluster in a Grafana shared by several clusters.')}
			</p>
		</details>
	{/if}
	<div class="buttons">
		<button class="secondary" onclick={setUp}>{t('Grafana settings…')}</button>
		<button class="primary" onclick={close}>{t('Close')}</button>
	</div>
</dialog>

<style>
	.dialog {
		position: fixed;
		inset: 0;
		z-index: 51;
		width: min(480px, calc(100vw - 32px));
		max-height: 85dvh;
		margin: auto;
		overflow: auto;
		padding: 20px 22px;
		border: 1px solid var(--border);
		border-radius: 12px;
		background: var(--surface-1);
		box-shadow: var(--shadow);
		color: var(--text);
	}
	.dialog::backdrop {
		background: rgb(16 21 34 / 45%);
	}
	h2 {
		margin: 0 0 12px;
		font-size: 17px;
		overflow-wrap: anywhere;
	}
	.own {
		margin-top: 14px;
		font-size: 12.5px;
	}
	.own summary {
		cursor: pointer;
		font-weight: 600;
	}
	.own p {
		margin: 6px 0;
	}
	.row {
		display: flex;
		gap: 6px;
	}
	.own input {
		flex: 1;
		min-width: 0;
		padding: 6px 8px;
		border: 1px solid var(--border);
		border-radius: 6px;
		background: var(--surface-1);
		color: var(--text);
	}
	.own button {
		padding: 5px 10px;
		border-radius: 6px;
	}
	.own ul {
		display: flex;
		flex-direction: column;
		gap: 4px;
		margin: 8px 0 0;
		padding: 0;
		list-style: none;
	}
	.own li {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 8px;
	}
	.own li span {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.fixed {
		display: flex;
		align-items: center;
		gap: 8px;
		margin-top: 10px;
	}
	.muted {
		color: var(--text-muted);
	}
	.buttons {
		display: flex;
		flex-wrap: wrap;
		justify-content: flex-end;
		gap: 8px;
		margin-top: 18px;
	}
	.buttons button {
		padding: 8px 14px;
		border-radius: 8px;
	}
	.primary {
		border: 1px solid var(--accent);
		background: var(--accent);
		color: var(--on-accent);
	}
	.secondary {
		border: 1px solid var(--border);
		background: var(--surface-1);
		color: var(--text);
	}
</style>
