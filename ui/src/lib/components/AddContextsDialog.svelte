<script lang="ts">
	import { t } from '../i18n';
	import { coreText } from '../i18n/errors';
	import { lightDismiss } from '../dismiss';
	import { backend, type NewContext } from '../api';
	import { nameProblems, suggestNames } from '../context-names';
	import { errorMessage } from '../format';
	import { app } from '../state.svelte';
	import Phrase from './Phrase.svelte';

	let { onclose }: { onclose: (added: string[]) => void } = $props();

	let box = $state<HTMLDialogElement>();
	let picker = $state<HTMLInputElement>();
	let text = $state('');
	let source = $state('');
	let found = $state<NewContext[]>([]);
	let chosen = $state<string[]>([]);
	/** The name each context is added under, by its name in the file. */
	let names = $state<Record<string, string>>({});
	let busy = $state(false);
	let dragging = $state(false);
	let error = $state<string | null>(null);

	$effect(() => {
		const previous = document.activeElement as HTMLElement | null;
		box?.showModal();
		return () => previous?.focus();
	});

	/** The text last read, and which reading is the latest, so an older answer cannot win. */
	let inspected: string | null = null;
	/** The file name the names were suggested from. */
	let suggestedFrom = '';
	let reading = 0;
	let pause: ReturnType<typeof setTimeout> | undefined;
	$effect(() => () => clearTimeout(pause));

	/** The names already there: the contexts, and any the core says are taken. */
	const existing = $derived(new Set([...app.contexts.map((c) => c.name), ...found.filter((c) => c.taken).map((c) => c.name)]));
	const problems = $derived(nameProblems(chosen, names, existing));
	const blocked = $derived(Object.keys(problems).length > 0);
	const finalName = (name: string) => (names[name] ?? name).trim();

	async function inspect() {
		clearTimeout(pause);
		if (text === inspected) {
			// The same text from a file of another name: suggest names from that one.
			if (source !== suggestedFrom && found.length) suggest(found);
			return;
		}
		inspected = text;
		const mine = ++reading;
		error = null;
		found = [];
		chosen = [];
		if (!text.trim()) return;
		try {
			const contexts = await backend.call('inspectKubeconfig', { text });
			if (mine !== reading) return;
			found = contexts;
			suggest(contexts);
			chosen = found.filter((c) => !c.problem).map((c) => c.name);
			if (!found.length) error = t('This kubeconfig has no contexts.');
		} catch (err) {
			if (mine === reading) error = errorMessage(err);
		}
	}

	function suggest(contexts: NewContext[]) {
		suggestedFrom = source;
		names = suggestNames(contexts, source, app.contexts.map((c) => c.name));
	}

	/** Pasted or typed text is read as soon as typing pauses, not only when the field is left. */
	function typed() {
		source = '';
		clearTimeout(pause);
		pause = setTimeout(inspect, 400);
	}

	async function read(file: File | undefined) {
		if (!file) return;
		if (file.size > 1024 * 1024) {
			error = t('{name} is larger than a kubeconfig should be.', { name: file.name });
			return;
		}
		text = await file.text();
		source = file.name;
		await inspect();
	}

	async function add() {
		busy = true;
		error = null;
		const added = chosen.map(finalName);
		const rename = Object.fromEntries(chosen.filter((name) => finalName(name) !== name).map((name) => [name, finalName(name)]));
		try {
			const was = app.cluster;
			const list = await backend.call('addContexts', { text, names: chosen, rename });
			await app.takeContexts(list, was);
			app.toast(added.length === 1 ? t('Added {name}', { name: added[0] }) : t('Added {n} contexts', { n: added.length }));
			onclose(added);
		} catch (err) {
			error = errorMessage(err);
		} finally {
			busy = false;
		}
	}
</script>

<dialog
	{@attach lightDismiss}
	class="dialog"
	aria-label={t('Add clusters')}
	bind:this={box}
	oncancel={(e) => {
		e.preventDefault();
		if (!busy) onclose([]);
	}}
>
	<h2>{t('Add clusters from a kubeconfig')}</h2>
	<p class="lead">
		{t('Kubri keeps the contexts you add in its own folder, readable only by you, and leaves your kubeconfig files as they are. helm and k9s plugins see them too.')}
	</p>
	<div
		class="drop"
		class:dragging
		role="region"
		aria-label={t('Drop a kubeconfig file here')}
		ondragover={(e) => {
			e.preventDefault();
			dragging = true;
		}}
		ondragleave={() => (dragging = false)}
		ondrop={(e) => {
			e.preventDefault();
			dragging = false;
			void read(e.dataTransfer?.files[0]);
		}}
	>
		<span>{t('Drop a kubeconfig file here, or')}</span>
		<button type="button" class="btn" onclick={() => picker?.click()}>{t('Choose file…')}</button>
		<input bind:this={picker} type="file" hidden onchange={(e) => read(e.currentTarget.files?.[0])} />
	</div>
	<label class="paste">
		<span>{source ? t('Or paste it (from {source})', { source }) : t('Or paste it')}</span>
		<textarea
			bind:value={text}
			rows="5"
			spellcheck="false"
			placeholder="apiVersion: v1&#10;kind: Config&#10;clusters: …"
			oninput={typed}
			onchange={inspect}
		></textarea>
	</label>

	{#if found.length}
		<fieldset>
			<legend>{t('Contexts in it')}</legend>
			{#each found as c (c.name)}
				<div class="context" class:off={!!c.problem}>
					<input type="checkbox" value={c.name} bind:group={chosen} disabled={!!c.problem} aria-label={t('Add {name}', { name: c.name })} />
					<span>
						{#if c.problem}
							<strong>{c.name}</strong>
						{:else}
							<input
								class="name"
								bind:value={names[c.name]}
								aria-label={t('Name of the context {name} in Kubri', { name: c.name })}
								aria-invalid={!!problems[c.name]}
								spellcheck="false"
								autocomplete="off"
							/>
							{#if finalName(c.name) !== c.name}
								<small class="renamed"><Phrase text={t('Called {name} in the file.')} code={{ name: c.name }} /></small>
							{/if}
							{#if problems[c.name]}<small class="problem">{problems[c.name]}</small>{/if}
						{/if}
						<small class="mono">{c.server ?? t('no server')}{c.namespace ? ` · ${c.namespace}` : ''}{c.user ? ` · ${c.user}` : ''}</small>
						{#if c.problem}
							<small class="problem">{coreText(c.problem)}</small>
						{:else if c.exec}
							<small class="exec"><Phrase text={t('Signs in by running {command}, which must be installed here.')} code={{ command: c.exec }} /></small>
						{/if}
					</span>
				</div>
			{/each}
		</fieldset>
	{/if}
	{#if error}<p class="error" role="alert">{error}</p>{/if}
	<div class="buttons">
		<button type="button" class="secondary" onclick={() => onclose([])} disabled={busy}>{t('Cancel')}</button>
		<button type="button" class="primary" onclick={add} disabled={busy || !chosen.length || blocked}>
			{busy ? t('Adding…') : chosen.length > 1 ? t('Add {n} contexts', { n: chosen.length }) : t('Add context')}
		</button>
	</div>
</dialog>

<style>
	.dialog {
		position: fixed;
		inset: 0;
		z-index: 51;
		width: min(620px, calc(100vw - 32px));
		max-height: 88dvh;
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
		margin: 0 0 6px;
		font-size: 17px;
	}
	.lead {
		margin: 0 0 14px;
		color: var(--text-muted);
		font-size: 13px;
	}
	.drop {
		display: flex;
		align-items: center;
		justify-content: center;
		gap: 10px;
		padding: 18px;
		border: 1.5px dashed var(--border);
		border-radius: 10px;
		color: var(--text-muted);
		font-size: 13px;
	}
	.drop.dragging {
		border-color: var(--accent);
		background: color-mix(in srgb, var(--accent) 6%, var(--surface-1));
	}
	.paste {
		display: grid;
		gap: 5px;
		margin-top: 12px;
		font-size: 12px;
		color: var(--text-muted);
	}
	textarea {
		padding: 8px;
		border: 1px solid var(--border);
		border-radius: 6px;
		background: var(--surface-1);
		color: var(--text);
		font-family: var(--mono);
		font-size: 12px;
		resize: vertical;
	}
	fieldset {
		display: grid;
		gap: 6px;
		margin: 14px 0 0;
		padding: 0;
		border: none;
	}
	legend {
		margin-bottom: 6px;
		font-size: 12px;
		font-weight: 600;
		color: var(--text-muted);
	}
	.context {
		display: grid;
		grid-template-columns: auto 1fr;
		gap: 10px;
		padding: 8px 10px;
		border: 1px solid var(--border);
		border-radius: 8px;
		font-size: 13px;
	}
	.context.off {
		opacity: 0.75;
	}
	.context input[type='checkbox'] {
		margin-top: 3px;
		accent-color: var(--accent);
	}
	.context span {
		display: grid;
		gap: 2px;
		min-width: 0;
	}
	.name {
		justify-self: start;
		width: min(100%, 320px);
		padding: 3px 6px;
		border: 1px solid var(--border);
		border-radius: 6px;
		background: var(--surface-1);
		color: var(--text);
		font: inherit;
		font-weight: 600;
	}
	.name[aria-invalid='true'] {
		border-color: var(--bad);
	}
	small {
		color: var(--text-muted);
		font-size: 12px;
		overflow-wrap: anywhere;
	}
	.mono,
	.renamed :global(code),
	.exec :global(code) {
		font-family: var(--mono);
	}
	.problem {
		color: var(--bad);
	}
	.exec {
		color: var(--warn);
	}
	.error {
		margin: 12px 0 0;
		padding: 10px 12px;
		border-radius: 8px;
		background: color-mix(in srgb, var(--bad) 10%, transparent);
		color: var(--bad);
		overflow-wrap: anywhere;
	}
	.buttons {
		display: flex;
		justify-content: flex-end;
		gap: 8px;
		margin-top: 16px;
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
	.primary:disabled {
		opacity: 0.6;
	}
	.secondary {
		border: 1px solid var(--border);
		background: var(--surface-1);
	}
</style>
