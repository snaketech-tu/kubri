<script lang="ts">
	import logo from '../assets/logo.svg';
	import { t } from '../i18n';
	import { keepStep, SETUP_STEPS, setupDone, stepName } from '../setup';
	import { lightDismiss } from '../dismiss';
	import { app } from '../state.svelte';
	import SetupAgents from './SetupAgents.svelte';
	import SetupClusters from './SetupClusters.svelte';
	import SetupSafety from './SetupSafety.svelte';
	import SetupWatch from './SetupWatch.svelte';
	import SetupDone from './SetupDone.svelte';
	import SetupWelcome from './SetupWelcome.svelte';

	/** The setup: one step at a time, each one skippable, with the steps listed beside it. */
	let box = $state<HTMLDialogElement>();
	const step = $derived(app.setupStep ?? 0);
	const last = $derived(step === SETUP_STEPS.length - 1);
	let heading = $state<HTMLHeadingElement>();

	$effect(() => {
		const previous = document.activeElement as HTMLElement | null;
		box?.showModal();
		return () => previous?.focus();
	});

	// Each step starts at its heading, so a screen reader reads it and Tab goes on from there.
	$effect(() => {
		void step;
		heading?.focus();
	});

	function go(to: number) {
		app.setupStep = Math.max(0, Math.min(to, SETUP_STEPS.length - 1));
		keepStep(app.setupStep);
	}

	/** Closes the setup; it does not open by itself again. */
	function finish(tour = false) {
		setupDone();
		app.setupStep = null;
		if (tour) app.tourOpen = true;
		else app.markTourSeen();
	}
</script>

<dialog
	{@attach lightDismiss}
	class="setup"
	aria-labelledby="setup-title"
	bind:this={box}
	oncancel={(e) => {
		e.preventDefault();
		finish();
	}}
>
	<nav aria-label={t('Steps')}>
		<div class="brand"><img class="logo" src={logo} alt="" />{t('Set up Kubri')}</div>
		<ol>
			{#each SETUP_STEPS as name, i (name)}
				<li>
					<button class:current={i === step} class:passed={i < step} aria-current={i === step ? 'step' : undefined} onclick={() => go(i)}>
						<span class="mark" aria-hidden="true">{i < step ? '✓' : i + 1}</span>
						{stepName(name)}
					</button>
				</li>
			{/each}
		</ol>
		<p class="hint">{t('Every step can be skipped. Later: :setup or the help.')}</p>
	</nav>
	<section>
		<div class="body">
			<p class="eyebrow">{stepName(SETUP_STEPS[step])}</p>
			{#if SETUP_STEPS[step] === 'welcome'}
				<h2 id="setup-title" tabindex="-1" bind:this={heading}>{t('Welcome to Kubri')}</h2>
				<SetupWelcome {step} />
			{:else if SETUP_STEPS[step] === 'clusters'}
				<h2 id="setup-title" tabindex="-1" bind:this={heading}>{t('Your clusters')}</h2>
				<SetupClusters />
			{:else if SETUP_STEPS[step] === 'agents'}
				<h2 id="setup-title" tabindex="-1" bind:this={heading}>{t('Connect AI agents')}</h2>
				<SetupAgents />
			{:else if SETUP_STEPS[step] === 'watch'}
				<h2 id="setup-title" tabindex="-1" bind:this={heading}>{t('Metrics, dashboards and logs')}</h2>
				<SetupWatch />
			{:else if SETUP_STEPS[step] === 'safety'}
				<h2 id="setup-title" tabindex="-1" bind:this={heading}>{t('Safety')}</h2>
				<SetupSafety />
			{:else}
				<h2 id="setup-title" tabindex="-1" bind:this={heading}>{t('Kubri is ready')}</h2>
				<SetupDone />
			{/if}
		</div>
		<footer>
			{#if step > 0}<button onclick={() => go(step - 1)}>{t('Back')}</button>{/if}
			<span class="grow"></span>
			<span class="count">{t('Step {n} of {total}', { n: step + 1, total: SETUP_STEPS.length })}</span>
			{#if last}
				<button onclick={() => finish(true)}>{t('Show the quick tour')}</button>
				<button class="primary" onclick={() => finish()}>{t('Start')}</button>
			{:else}
				<button onclick={() => finish()}>{t('Skip the setup')}</button>
				<button class="primary" onclick={() => go(step + 1)}>{t('Next')}</button>
			{/if}
		</footer>
	</section>
</dialog>

<style>
	.setup {
		position: fixed;
		inset: 0;
		z-index: 55;
		display: flex;
		width: min(940px, calc(100vw - 32px));
		height: min(640px, calc(100dvh - 32px));
		margin: auto;
		padding: 0;
		overflow: hidden;
		border: 1px solid var(--border);
		border-radius: 14px;
		background: var(--surface-1);
		box-shadow: var(--shadow);
		color: var(--text);
	}
	.setup::backdrop {
		background: rgb(16 21 34 / 45%);
	}
	nav {
		display: flex;
		flex: 0 0 220px;
		flex-direction: column;
		padding: 22px 16px;
		border-right: 1px solid var(--border);
		background: var(--surface-2);
	}
	.brand {
		display: flex;
		align-items: center;
		gap: 10px;
		margin: 0 0 18px;
		font-weight: 600;
	}
	.logo {
		width: 22px;
		height: 22px;
	}
	ol {
		display: flex;
		flex-direction: column;
		gap: 4px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	ol button {
		display: flex;
		align-items: center;
		gap: 10px;
		width: 100%;
		padding: 7px 10px;
		border: 0;
		border-radius: 8px;
		background: none;
		color: var(--text-muted);
		text-align: left;
	}
	ol button.current {
		background: var(--surface-1);
		color: var(--text);
		font-weight: 600;
	}
	ol button.passed {
		color: var(--text);
	}
	.mark {
		display: inline-grid;
		place-items: center;
		width: 22px;
		height: 22px;
		border: 1px solid var(--border);
		border-radius: 50%;
		font-size: 11.5px;
	}
	.current .mark {
		border-color: var(--accent);
		color: var(--accent);
	}
	.passed .mark {
		border-color: var(--ok);
		background: var(--ok);
		color: var(--surface-1);
	}
	.hint {
		margin: auto 0 0;
		color: var(--text-muted);
		font-size: 12px;
	}
	section {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
	}
	.body {
		flex: 1;
		overflow: auto;
		padding: 24px 28px;
	}
	.eyebrow {
		margin: 0 0 4px;
		color: var(--text-muted);
		font-size: 11.5px;
		font-weight: 600;
		letter-spacing: 0.06em;
		text-transform: uppercase;
	}
	h2 {
		margin: 0 0 8px;
		font-size: 21px;
	}
	h2:focus,
	h2:focus-visible {
		outline: none;
	}
	footer {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 12px 28px;
		border-top: 1px solid var(--border);
	}
	footer button {
		padding: 7px 14px;
		border: 1px solid var(--border);
		border-radius: 8px;
		background: var(--surface-1);
	}
	footer .primary {
		border-color: var(--accent);
		background: var(--accent);
		color: var(--on-accent);
	}
	.grow {
		flex: 1;
	}
	.count {
		color: var(--text-muted);
		font-size: 12.5px;
	}
	@media (max-width: 720px) {
		nav {
			display: none;
		}
	}
</style>
