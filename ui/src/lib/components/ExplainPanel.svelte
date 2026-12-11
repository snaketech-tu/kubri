<script lang="ts">
	import { t } from '../i18n';
	import { lightDismiss } from '../dismiss';
	import { untrack } from 'svelte';
	import { backend, type ExplainAnswer, type ExplainPrompt, type ExplainSubject } from '../api';
	import { errorMessage } from '../format';
	import { app } from '../state.svelte';
	import { explainBlocker, providerName, runsCommand } from '../explain';
	import Icon from './Icon.svelte';
	import Markdown from './Markdown.svelte';
	import ExplainQuickStart from './ExplainQuickStart.svelte';
	import Phrase from './Phrase.svelte';

	let { subject }: { subject: ExplainSubject } = $props();

	let box = $state<HTMLDialogElement>();
	let send = $state<HTMLButtonElement>();
	let prompt = $state<ExplainPrompt | null>(null);
	let answer = $state<ExplainAnswer | null>(null);
	let error = $state<string | null>(null);
	let phase = $state<'gathering' | 'preview' | 'asking' | 'answered'>('gathering');
	/** Answers of a closed panel are dropped. */
	let open = true;

	const blocker = $derived(prompt ? explainBlocker(prompt) : null);

	$effect(() => {
		const previous = document.activeElement as HTMLElement | null;
		box?.showModal();
		void untrack(gather);
		return () => {
			open = false;
			previous?.focus();
		};
	});

	async function gather() {
		phase = 'gathering';
		error = null;
		try {
			prompt = await backend.explainPrompt(subject);
			phase = 'preview';
			// Sending is one key away once the prompt is read, never before.
			setTimeout(() => send?.focus());
		} catch (err) {
			error = errorMessage(err);
		}
	}

	async function ask() {
		if (!prompt || blocker) return;
		phase = 'asking';
		error = null;
		try {
			const reply = await backend.explain(prompt.text);
			if (!open) return;
			answer = reply;
			phase = 'answered';
		} catch (err) {
			if (!open) return;
			error = errorMessage(err);
			phase = 'preview';
		}
	}

	function copy() {
		if (!answer) return;
		navigator.clipboard.writeText(answer.text).then(
			() => app.toast(t('Copied the answer')),
			(err: unknown) => app.toast(errorMessage(err), 'bad')
		);
	}

	function close() {
		app.explaining = null;
	}

	function settings() {
		close();
		app.showConfig('explain');
	}
</script>

<dialog
	{@attach lightDismiss}
	class="panel"
	aria-label={t('Explain')}
	bind:this={box}
	oncancel={(e) => {
		e.preventDefault();
		close();
	}}
>
	<header>
		<div>
			<h2>{t('Explain')}</h2>
			<p class="muted">{prompt?.title ?? t('Gathering what Kubri knows…')}</p>
		</div>
		<button class="icon" onclick={close} aria-label={t('Close')} title={t('Close (Esc)')}><Icon name="close" size={16} /></button>
	</header>

	<div class="body">
		{#if phase === 'gathering' && !error}
			<p class="muted">{t('Gathering the object, its events and logs…')}</p>
		{/if}

		{#if blocker}
			<div class="notice">
				<p>{blocker}</p>
				{#if prompt?.provider === 'none'}
					<ExplainQuickStart onpicked={gather} />
				{/if}
				<button class="secondary" onclick={settings}>{t('Open Explain settings')}</button>
			</div>
		{/if}

		{#if error}
			<p class="error" role="alert">{error}</p>
		{/if}

		{#if phase === 'asking'}
			<p class="waiting" role="status">
				<span class="spinner" aria-hidden="true"></span>
				{t('Asking {model}… this can take a minute.', { model: prompt?.model ?? (prompt ? providerName(prompt.provider) : '') })}
			</p>
		{/if}

		{#if answer && phase === 'answered'}
			<section class="answer" aria-label={t('Answer')}>
				<Markdown text={answer.text} />
				<p class="meta">
					{answer.cutShort
						? t('Answered by {model}. The answer was cut short at the length limit. Models can be wrong: check before you change anything.', { model: answer.model })
						: t('Answered by {model}. Models can be wrong: check before you change anything.', { model: answer.model })}
				</p>
			</section>
		{/if}

		{#if prompt}
			<details class="sent" open={phase !== 'answered'}>
				<summary>{phase === 'answered' ? t('What was sent') : t('What will be sent')}</summary>
				<p class="muted small">
					{#if prompt.endpoint && runsCommand(prompt.provider)}
						<Phrase
							text={prompt.model ? t('To {provider}, model {model}, run as {endpoint}.', { model: prompt.model }) : t('To {provider}, run as {endpoint}.')}
							strong={{ provider: providerName(prompt.provider) }}
							code={{ endpoint: prompt.endpoint }}
						/>
					{:else if prompt.endpoint}
						<Phrase
							text={prompt.model ? t('To {provider}, model {model}, at {endpoint}.', { model: prompt.model }) : t('To {provider}, at {endpoint}.')}
							strong={{ provider: providerName(prompt.provider) }}
							code={{ endpoint: prompt.endpoint }}
						/>
					{/if}
					<Phrase text={t('Secret values, tokens, passwords and keys are hidden as {hidden}. Nothing is sent before you press Send.')} code={{ hidden: '<hidden>' }} />
				</p>
				<pre>{prompt.text}</pre>
				<details class="system">
					<summary>{t('Instructions for the model')}</summary>
					<pre>{prompt.system}</pre>
				</details>
			</details>
		{/if}
	</div>

	<footer>
		{#if phase === 'answered' && answer}
			<button class="secondary" onclick={copy}>{t('Copy answer')}</button>
			<button class="secondary" onclick={gather}>{t('Ask again')}</button>
			<button class="primary" onclick={close}>{t('Close')}</button>
		{:else}
			<button class="secondary" onclick={close}>{t('Cancel')}</button>
			{#if error && !prompt}
				<button class="primary" onclick={gather}>{t('Try again')}</button>
			{:else}
				<button class="primary" bind:this={send} onclick={ask} disabled={!prompt || !!blocker || phase !== 'preview'}>
					{error ? t('Send again') : t('Send')}
				</button>
			{/if}
		{/if}
	</footer>
</dialog>

<style>
	.panel {
		position: fixed;
		inset: 0 0 0 auto;
		z-index: 70;
		display: flex;
		flex-direction: column;
		width: min(600px, 100vw);
		max-width: 100vw;
		height: 100dvh;
		max-height: 100dvh;
		margin: 0;
		padding: 0;
		border: none;
		border-left: 1px solid var(--border);
		background: var(--surface-1);
		box-shadow: var(--shadow);
		color: var(--text);
	}
	.panel::backdrop {
		background: rgb(16 21 34 / 25%);
	}
	header {
		display: flex;
		align-items: flex-start;
		justify-content: space-between;
		gap: 12px;
		padding: 16px 20px 12px;
		border-bottom: 1px solid var(--border);
	}
	h2 {
		margin: 0 0 2px;
		font-size: 17px;
	}
	header p {
		margin: 0;
		overflow-wrap: anywhere;
	}
	.icon {
		padding: 4px;
		border: none;
		border-radius: 6px;
		background: none;
		color: var(--text-muted);
	}
	.body {
		flex: 1;
		min-height: 0;
		overflow: auto;
		padding: 16px 20px;
	}
	footer {
		display: flex;
		justify-content: flex-end;
		gap: 8px;
		padding: 12px 20px;
		border-top: 1px solid var(--border);
	}
	footer button {
		padding: 8px 14px;
		border-radius: 8px;
	}
	.primary {
		border: 1px solid var(--accent);
		background: var(--accent);
		color: var(--on-accent);
	}
	.primary:disabled {
		opacity: 0.5;
	}
	.secondary {
		border: 1px solid var(--border);
		background: var(--surface-1);
	}
	.muted {
		color: var(--text-muted);
	}
	.small {
		font-size: 12px;
	}
	.error {
		padding: 10px 12px;
		border-radius: 8px;
		background: color-mix(in srgb, var(--bad) 10%, transparent);
		color: var(--bad);
		overflow-wrap: anywhere;
	}
	.notice {
		margin: 0 0 14px;
		padding: 12px 14px;
		border: 1px solid var(--border);
		border-radius: 8px;
		background: var(--surface-2);
	}
	.notice p {
		margin: 0 0 10px;
	}
	.notice button {
		padding: 5px 10px;
		border-radius: 6px;
	}
	.waiting {
		display: flex;
		align-items: center;
		gap: 10px;
		color: var(--text-muted);
	}
	.spinner {
		width: 14px;
		height: 14px;
		border: 2px solid var(--border);
		border-top-color: var(--accent);
		border-radius: 50%;
		animation: spin 0.9s linear infinite;
	}
	@keyframes spin {
		to {
			transform: rotate(360deg);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.spinner {
			animation: none;
		}
	}
	.answer {
		margin: 0 0 16px;
	}
	.meta {
		margin: 12px 0 0;
		color: var(--text-muted);
		font-size: 12px;
	}
	.sent > summary,
	.system > summary {
		cursor: pointer;
		font-size: 13px;
		font-weight: 600;
	}
	.sent > p {
		margin: 8px 0;
	}
	.system {
		margin-top: 10px;
	}
	pre {
		max-height: 50dvh;
		margin: 8px 0 0;
		padding: 10px 12px;
		overflow: auto;
		border-radius: 8px;
		background: var(--surface-2);
		font-family: var(--mono);
		font-size: 12px;
		line-height: 1.45;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.sent :global(code) {
		font-family: var(--mono);
		font-size: 12px;
	}
</style>
