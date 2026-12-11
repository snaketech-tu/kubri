<script lang="ts">
	import { untrack } from 'svelte';
	import { t } from '../i18n';
	import { backend, type ExplainClis, type ExplainProvider, type ExplainSettings } from '../api';
	import { ANTHROPIC_MODELS, CLAUDE_CODE_MODELS, CLI_PROVIDERS, OPENROUTER_AUTO, TEST_QUESTION, cliCommand, cliState, providerName, runsCommand } from '../explain';
	import { errorMessage } from '../format';
	import { coreText } from '../i18n/errors';
	import { app } from '../state.svelte';
	import Phrase from './Phrase.svelte';

	const explain = $derived(app.prefs.settings.explain);
	let hasKey = $state<boolean | null>(null);
	let key = $state('');
	let saving = $state(false);

	/** Where Claude Code and Codex are, or why they cannot be used here; null until known. */
	let clis = $state<ExplainClis | null>(null);
	let checking = $state(false);

	/** Where to read how to install each tool. */
	const INSTALL: Record<string, string> = {
		claude: 'https://code.claude.com/docs/en/setup',
		codex: 'https://developers.openai.com/codex/cli',
		antigravity: 'https://antigravity.google/docs/getting-started'
	};

	/** The providers that take an API key or an address, each with what it is for. */
	const REMOTE = $derived<[ExplainProvider, string, string][]>([
		['anthropic', 'Anthropic', t('Claude models, with your Anthropic API key')],
		['openai', t('OpenAI-compatible'), t('OpenAI, or a local model in Ollama or LM Studio')],
		['openrouter', 'OpenRouter', t('One key for the models of many providers')]
	]);

	/** What the last test answered, or why it failed. */
	let tested = $state<{ ok: boolean; text: string } | null>(null);
	let testing = $state(false);

	const cli = $derived(clis?.clis.find((c) => c.provider === explain.provider) ?? null);

	/** The placeholders of the model and address fields, by provider. */
	const MODEL: Record<string, string> = {
		anthropic: ANTHROPIC_MODELS[0],
		openrouter: OPENROUTER_AUTO
	};
	const ADDRESS: Record<string, string> = {
		anthropic: 'https://api.anthropic.com',
		openai: 'https://api.openai.com/v1',
		openrouter: 'https://openrouter.ai/api/v1'
	};

	/** Its own signal, so that saving the model or address keeps a key being typed. */
	const chosen = $derived(explain.provider);

	// Each provider keeps its own key, so whether one is stored changes with the provider.
	$effect(() => {
		const provider = chosen;
		hasKey = null;
		key = '';
		if (provider === 'none' || runsCommand(provider)) return;
		backend.explainKey(provider).then(
			(k) => {
				if (explain.provider === provider) hasKey = k.hasKey;
			},
			() => {}
		);
	});

	// The server forgets a stored key when the address changes, so it never goes elsewhere.
	const address = $derived(explain.baseUrl);
	let lastAddress = untrack(() => address);
	$effect(() => {
		const now = address;
		if (now === lastAddress) return;
		lastAddress = now;
		const provider = untrack(() => explain.provider);
		if (provider === 'none' || runsCommand(provider)) return;
		backend.explainKey(provider).then(
			(k) => {
				if (explain.provider === provider) hasKey = k.hasKey;
			},
			() => {}
		);
	});

	$effect(() => {
		void untrack(check);
	});

	async function check() {
		checking = true;
		try {
			clis = await backend.call('explainClis');
		} catch {
			clis = null;
		} finally {
			checking = false;
		}
	}

	/** How Kubri keeps a tool from doing anything but answer. */
	function lockedDown(command: ExplainProvider): string {
		if (command === 'claude') return t('Kubri runs it in an empty folder with all its tools turned off, so it only sees what you saw before sending.');
		if (command === 'antigravity') {
			return t('Kubri runs it in an empty folder without files or a terminal, and stops it if it tries to use a tool. Its own hooks and MCP servers keep Explain from using it.');
		}
		return t('Kubri runs it in an empty folder in its read-only sandbox, so it cannot change anything.');
	}

	function update(change: Partial<ExplainSettings>) {
		tested = null;
		void app.prefs.setExplainSettings({ ...explain, ...change });
	}

	/** Picks a provider; the core brings back the model and address it had last time. */
	function pick(provider: ExplainProvider) {
		update({ provider, model: '', baseUrl: '' });
	}

	async function test() {
		testing = true;
		tested = null;
		try {
			const reply = await backend.explain(TEST_QUESTION);
			tested = { ok: true, text: t('It works: {model} answered.', { model: reply.model }) };
		} catch (err) {
			tested = { ok: false, text: errorMessage(err) };
		} finally {
			testing = false;
		}
	}

	async function saveKey(value: string | null) {
		const provider = explain.provider;
		saving = true;
		try {
			const saved = (await backend.setExplainKey(provider, value)).hasKey;
			if (explain.provider === provider) hasKey = saved;
			key = '';
			app.toast(value ? t('Saved the API key') : t('Removed the API key'));
		} catch (err) {
			app.toast(errorMessage(err), 'bad');
		} finally {
			saving = false;
		}
	}

	/** Whether the key goes into the system keychain, or else into a file only the user can read. */
	const keychain = $derived(backend.desktop && /Mac|Win/.test(navigator.userAgent));
</script>

<div class="block">
	<h2 id="config-explain">{t('Explain')}</h2>
	<p class="muted">
		{t('Explain asks a model of your choice about a pod, an event, log lines, a finding or a failed action, with your own API key or through Claude Code, Codex or Antigravity if you use them. You always see what will be sent first, with secret values hidden. While it is off, nothing is sent anywhere.')}
	</p>

	{#snippet choice(value: ExplainProvider, label: string, note: string, state: string, disabled: boolean)}
		<label class="choice {state}" class:active={explain.provider === value} class:disabled>
			<input type="radio" name="explain-provider" {value} {disabled} checked={explain.provider === value} onchange={() => pick(value)} />
			<strong>{label}</strong>
			{#if note}<span class="note">{note}</span>{/if}
		</label>
	{/snippet}

	<div class="providers" role="radiogroup" aria-label={t('Provider')}>
		<div class="choices">
			{@render choice('none', t('Off'), t('Nothing is sent anywhere'), '', false)}
		</div>
		<p class="group" id="explain-local">{t('On this computer, without an API key')}</p>
		<div class="choices" role="group" aria-labelledby="explain-local">
			{#each CLI_PROVIDERS as provider (provider)}
				{@const status = cliState(clis, provider, checking)}
				{@render choice(provider, providerName(provider), status.text, status.state, status.state === 'unavailable' && explain.provider !== provider)}
			{/each}
		</div>
		{#if clis?.reason && !runsCommand(explain.provider)}
			<p class="muted small">{coreText(clis.reason)}</p>
		{/if}
		<p class="group" id="explain-remote">{t('With an API key or a local model')}</p>
		<div class="choices" role="group" aria-labelledby="explain-remote">
			{#each REMOTE as [value, label, note] (value)}
				{@render choice(value, label, note, '', false)}
			{/each}
		</div>
	</div>

	{#if runsCommand(explain.provider)}
		{@const command = explain.provider}
		<div class="fields">
			{#if clis?.reason}
				<p class="state" role="status">{coreText(clis.reason)}</p>
			{:else if clis && !cli?.path}
				<p class="state" role="status">
					<Phrase text={t('Kubri finds no {command} command on this computer. Install {name}, sign in once, then check again.')} code={{ command: cliCommand(command) }} strong={{ name: providerName(command) }} />
					<a href={INSTALL[command]} target="_blank" rel="noreferrer">{t('How to install {name}', { name: providerName(command) })}</a>
				</p>
			{:else if cli?.path}
				<p class="muted small found">
					<Phrase
						text={cli.version ? t('Runs {path}, version {version}, with the account you signed in with there. It needs no API key.') : t('Runs {path} with the account you signed in with there. It needs no API key.')}
						code={{ path: cli.path, version: cli.version ?? '' }}
					/>
				</p>
			{/if}
			<label>
				<span>{t('Model')}</span>
				<input
					list={command === 'claude' ? 'explain-cli-models' : undefined}
					value={explain.model}
					placeholder={t('{name}’s own default', { name: providerName(command) })}
					onchange={(e) => update({ model: e.currentTarget.value })}
				/>
				{#if command === 'claude'}
					<datalist id="explain-cli-models">
						{#each CLAUDE_CODE_MODELS as model (model)}<option value={model}></option>{/each}
					</datalist>
				{/if}
			</label>
			<p class="muted small hint">
				{lockedDown(command)}
				{#if !clis?.reason}
					<button type="button" class="link" disabled={checking} onclick={check}>{t('Check again')}</button>
				{/if}
			</p>
		</div>
	{:else if explain.provider !== 'none'}
		<div class="fields">
			<label>
				<span>{t('Model')}</span>
				<input
					list={explain.provider === 'anthropic' ? 'explain-models' : undefined}
					value={explain.model}
					placeholder={MODEL[explain.provider] ?? t('such as gpt-5 or llama3.2')}
					onchange={(e) => update({ model: e.currentTarget.value })}
				/>
				{#if explain.provider === 'anthropic'}
					<datalist id="explain-models">
						{#each ANTHROPIC_MODELS as model (model)}<option value={model}></option>{/each}
					</datalist>
				{/if}
			</label>
			<label>
				<span>{t('Address')}</span>
				<input
					value={explain.baseUrl}
					placeholder={ADDRESS[explain.provider]}
					onchange={(e) => update({ baseUrl: e.currentTarget.value })}
				/>
			</label>
			{#if explain.provider === 'openrouter'}
				<p class="muted small hint">
					<Phrase
						text={t('One key reaches the models of many providers. Name one as {models} lists it; without a name, OpenRouter picks one for each question. Make a key at {keys}.')}
						mono={{ models: 'openrouter.ai/models', keys: 'openrouter.ai/keys' }}
					/>
				</p>
			{/if}
			{#if explain.provider === 'openai'}
				<p class="muted small hint">
					<Phrase
						text={t('Any endpoint with OpenAI’s chat completions works. For Ollama on this computer, use {url} and a model you pulled; it needs no key.')}
						code={{ url: 'http://localhost:11434/v1' }}
					/>
				</p>
			{/if}
			<form
				class="key"
				onsubmit={(e) => {
					e.preventDefault();
					if (key.trim()) void saveKey(key);
				}}
			>
				<span>{t('API key')}</span>
				<input
					type="password"
					autocomplete="off"
					bind:value={key}
					placeholder={hasKey ? t('A key is stored; type a new one to replace it') : t('Paste your key')}
					aria-label={t('API key')}
				/>
				<button type="submit" class="small" disabled={saving || !key.trim()}>{t('Save')}</button>
				{#if hasKey}<button type="button" class="small" disabled={saving} onclick={() => saveKey(null)}>{t('Remove')}</button>{/if}
			</form>
			<p class="muted small hint">
				{#if hasKey}{keychain ? t('A key is stored in the system keychain.') : t('A key is stored in a file in Kubri’s config folder that only you can read.')}{:else}{t('No key is stored.')}{/if} {t('Each provider has its own key. Kubri never shows it again and never writes it into the settings file.')}
			</p>
		</div>
	{/if}

	{#if explain.provider !== 'none'}
		<div class="test">
			<button type="button" class="small" disabled={testing} onclick={test}>{testing ? t('Testing…') : t('Test')}</button>
			{#if tested}
				<span role="status" class:bad={!tested.ok} class:ok={tested.ok}>{tested.text}</span>
			{:else}
				<span class="muted small">{t('Sends a short test question, with nothing from your clusters.')}</span>
			{/if}
		</div>
	{/if}
</div>

<style>
	.block {
		margin-bottom: 14px;
		padding: 16px 18px;
		border: 1px solid var(--border);
		border-radius: 10px;
		background: var(--surface-1);
	}
	h2 {
		margin: 0 0 8px;
		font-size: 15px;
	}
	p {
		margin: 0 0 12px;
	}
	.muted {
		color: var(--text-muted);
	}
	.small {
		font-size: 12px;
	}
	/* Holds the hidden radio buttons, which would otherwise stretch the window. */
	.providers {
		position: relative;
		max-width: 620px;
		margin-bottom: 14px;
	}
	.group {
		margin: 12px 0 6px;
		color: var(--text-muted);
		font-size: 12px;
		font-weight: 600;
	}
	.choices {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(180px, 1fr));
		gap: 8px;
	}
	.choice {
		display: grid;
		gap: 2px;
		padding: 8px 12px;
		border: 1px solid var(--border);
		border-radius: 8px;
		font-size: 13px;
		cursor: pointer;
	}
	.choice .note {
		color: var(--text-muted);
		font-size: 12px;
	}
	.choice.found .note {
		color: var(--ok);
	}
	.choice.found .note::before {
		content: '● ';
	}
	.choice.active {
		border-color: var(--accent);
		box-shadow: inset 0 0 0 1px var(--accent);
		background: var(--surface-2);
	}
	.choice.disabled {
		opacity: 0.6;
		cursor: default;
	}
	.choice:focus-within {
		outline: 2px solid var(--accent);
		outline-offset: 1px;
	}
	.providers input {
		position: absolute;
		opacity: 0;
		pointer-events: none;
	}
	.test {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 10px;
		margin-top: 12px;
		font-size: 13px;
	}
	.test .ok {
		color: var(--ok);
	}
	.test .bad {
		color: var(--bad);
	}
	.fields {
		display: grid;
		gap: 10px;
		max-width: 620px;
	}
	.fields > label,
	.key {
		display: grid;
		grid-template-columns: 80px 1fr;
		align-items: center;
		gap: 10px;
		font-size: 13px;
	}
	.key {
		grid-template-columns: 80px 1fr auto auto;
		margin: 0;
	}
	.hint {
		margin: -4px 0 0 90px;
	}
	.state,
	.found {
		margin: 0;
	}
	.state {
		padding: 8px 10px;
		border: 1px solid var(--border);
		border-radius: 6px;
		background: var(--surface-2);
		font-size: 13px;
	}
	.state a {
		margin-left: 6px;
	}
	.found :global(code),
	.state :global(code) {
		font-family: var(--mono);
		word-break: break-all;
	}
	button.link {
		padding: 0;
		border: 0;
		background: none;
		color: var(--accent);
		font: inherit;
		cursor: pointer;
	}
	button.link:disabled {
		color: var(--text-muted);
		cursor: default;
	}
	input:not([type='radio']) {
		min-width: 0;
		padding: 6px 8px;
		border: 1px solid var(--border);
		border-radius: 6px;
		background: var(--surface-1);
		color: var(--text);
		font-size: 13px;
	}
	.hint :global(code) {
		font-family: var(--mono);
	}
	button.small {
		padding: 5px 10px;
		border: 1px solid var(--border);
		border-radius: 6px;
		background: var(--surface-1);
		font-size: 12px;
	}
	@media (max-width: 640px) {
		.fields > label,
		.key {
			grid-template-columns: 1fr;
		}
		.hint {
			margin-left: 0;
		}
	}
</style>
