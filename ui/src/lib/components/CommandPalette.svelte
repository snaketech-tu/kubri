<script lang="ts">
	import { onMount } from 'svelte';
	import { backend, type SearchHit } from '../api';
	import { namesAction, suggest, type Suggestion } from '../commands';
	import type { RecentObject } from '../search';
	import { isTauri } from '@tauri-apps/api/core';
	import { stepZoom } from '../appearance';
	import { forwardLink, openForward } from '../actions';
	import { app, favoriteLabel } from '../state.svelte';
	import { lightDismiss } from '../dismiss';
	import { session } from '../session.svelte';
	import { t } from '../i18n';

	let input = $state('');
	let active = $state(0);
	let field = $state<HTMLInputElement>();
	let box = $state<HTMLDialogElement>();
	/** Objects whose name has what is typed, found as it is typed. */
	let hits = $state.raw<SearchHit[]>([]);
	let asked = 0;

	const term = $derived(input.trim().replace(/^:/, ''));
	/** One word that might be part of an object's name rather than a command. */
	const lookup = $derived(term.length >= 3 && !/\s/.test(term) && !term.includes(':') ? term : '');

	const where = (namespace: string | null | undefined, context: string | null | undefined) =>
		[namespace, context && context !== app.cluster?.context ? context : ''].filter(Boolean).join(' · ');
	const recentSuggestion = (o: RecentObject): Suggestion => ({
		label: o.name,
		detail: [o.kind, where(o.namespace, o.context), t('recent')].filter(Boolean).join(' · '),
		action: {
			type: 'object',
			target: { context: o.context, resource: { group: o.group, version: o.version, plural: o.plural }, namespace: o.namespace, name: o.name },
			kind: o.kind
		}
	});

	const objects = $derived.by((): Suggestion[] => {
		const recent = app.pins.recent.filter((o) => o.name.toLowerCase().includes(lookup.toLowerCase())).slice(0, 4).map(recentSuggestion);
		const seen = new Set(recent.map((s) => `${s.detail}/${s.label}`));
		const found = hits
			.map((h): Suggestion => ({
				label: h.object.name,
				detail: [h.kind, where(h.object.namespace, h.object.context)].filter(Boolean).join(' · '),
				action: { type: 'object', target: h.object, kind: h.kind }
			}))
			.filter((s) => !seen.has(`${s.detail} · recent/${s.label}`));
		return [...recent, ...found];
	});

	$effect(() => {
		const text = lookup;
		const mine = ++asked;
		hits = [];
		if (!text || !app.cluster) return;
		const timer = setTimeout(async () => {
			try {
				const result = await backend.call('search', { text, kinds: [], allKinds: false, namespace: null, labels: '', fields: [], contexts: [], limit: 8 });
				if (mine === asked) hits = result.hits;
			} catch {
				// The palette still offers commands.
			}
		}, 250);
		return () => clearTimeout(timer);
	});

	/** What can be done with the row under the cursor, found by name. */
	const forRow = $derived.by((): Suggestion[] => {
		const found = app.rowActions?.();
		if (!found) return [];
		return found.actions.map((a) => ({
			label: a.label.replace(/…$/, ''),
			detail: `${a.disabled ? t('Not allowed') : t('Action')} · ${found.label}`,
			action: { type: 'call', run: a.run }
		}));
	});

	/** Commands of the app itself. */
	const appCommands = $derived.by((): Suggestion[] => {
		const out: Suggestion[] = [
			{
				label: t('Switch to dark or light mode'),
				detail: t('Command · appearance'),
				action: { type: 'call', run: () => app.appearance.toggleScheme() }
			},
			{ label: t('Show the keyboard shortcuts'), detail: t('Command · help'), action: { type: 'help' } }
		];
		// Read-only is decided at the computer; a remote device cannot lock or unlock.
		if (!session.remote) {
			out.splice(1, 0, {
				label: app.readOnly ? t('Turn read-only off') : t('Turn read-only on'),
				detail: t('Command · this context'),
				action: { type: 'call', run: () => app.rails.toggleReadOnly() }
			});
		}
		if (isTauri()) {
			out.push(
				{ label: t('Zoom in'), detail: t('Command · appearance'), action: { type: 'call', run: () => app.appearance.setZoom(stepZoom(app.appearance.zoom, 1)) } },
				{ label: t('Zoom out'), detail: t('Command · appearance'), action: { type: 'call', run: () => app.appearance.setZoom(stepZoom(app.appearance.zoom, -1)) } },
				{ label: t('Reset the zoom'), detail: t('Command · appearance'), action: { type: 'call', run: () => app.appearance.setZoom(1) } }
			);
		}
		return out;
	});

	/** The favorite port-forwards of this context, to start, stop or open by their name. */
	const favoriteCommands = $derived.by((): Suggestion[] => {
		if (session.remote || !app.cluster || app.cluster.snapshot) return [];
		const detail = t('Port-forward favorite');
		return app.favorites.here.flatMap((f): Suggestion[] => {
			const name = favoriteLabel(f);
			const running = app.favorites.running(f);
			const toggle: Suggestion = {
				label: running ? t('Stop {name}', { name }) : t('Start {name}', { name }),
				detail,
				action: { type: 'call', run: () => void app.favorites.switch(f) }
			};
			if (!running) return [toggle];
			const label = forwardLink(running).web ? t('Open {name}', { name }) : t('Copy the address of {name}', { name });
			return [{ label, detail, action: { type: 'call', run: () => openForward(running) } }, toggle];
		});
	});

	/** Actions and commands whose name has the words typed, once there is something to match. */
	const doings = $derived.by((): Suggestion[] => {
		const words = term.toLowerCase().split(/\s+/).filter(Boolean);
		if (!words.length) return [];
		const matches = (s: Suggestion) => words.every((w) => s.label.toLowerCase().includes(w));
		return [...forRow, ...appCommands, ...favoriteCommands].filter(matches).slice(0, 6);
	});

	// A verb such as `restart` or `scale` asks for the action, so it comes before kinds that
	// merely start with the same letters.
	const named = $derived(doings.filter((s) => namesAction(s.label, term, app.resources)));

	const suggestions = $derived(
		input.trim()
			? [
					...named,
					...suggest(input, app.resources, app.contexts, app.namespaces, app.paletteConfig),
					...doings.filter((s) => !named.includes(s)),
					...(lookup ? objects : []),
					...(/^(search|find|grep)\b/i.test(term)
						? []
						: [{ label: `search ${term}`, detail: t('Search objects by name, label and field'), action: { type: 'search', query: term } } as Suggestion])
				]
			: [
					...forRow.slice(0, 6),
					...app.pins.recent.slice(0, 5).map(recentSuggestion),
					...suggest('ctx', app.resources, app.contexts, app.namespaces).slice(0, 3),
					...suggest('po', app.resources, app.contexts, app.namespaces).slice(0, 1),
					...suggest('deploy', app.resources, app.contexts, app.namespaces).slice(0, 1),
					...suggest('svc', app.resources, app.contexts, app.namespaces).slice(0, 1)
				]
	);

	$effect(() => {
		void input;
		active = 0;
	});

	/**
	 * What Enter would run, written after what is typed: the rest of it when it goes on from the
	 * typed text, such as `ds` after `po`, else all of it, such as `pods shop` for `po sh`.
	 */
	const ghost = $derived.by((): { rest: string; whole: boolean } | null => {
		const s = suggestions[active];
		if (!term || !s || s.refused || input !== input.trimStart()) return null;
		const typed = input.replace(/^:/, '');
		if (s.label === typed.trimEnd()) return null;
		if (s.label.toLowerCase().startsWith(typed.toLowerCase())) return { rest: s.label.slice(typed.length), whole: false };
		return { rest: s.label, whole: true };
	});

	// Closing gives the focus back to where it was, if that is still on screen.
	$effect(() => {
		const previous = document.activeElement as HTMLElement | null;
		box?.showModal();
		return () => {
			if (previous?.isConnected) previous.focus();
		};
	});

	$effect(() => {
		field?.focus();
	});

	// `:ctx` offers contexts added to the kubeconfig since Kubri started.
	onMount(() => {
		void app.reloadContexts(true);
	});

	function close() {
		app.paletteOpen = false;
	}

	function run(s: Suggestion | undefined) {
		// Such as a namespace that does not exist: the reason shows beside it.
		if (!s || s.refused) return;
		close();
		void app.run(s.action);
	}

	function onkeydown(e: KeyboardEvent) {
		switch (e.key) {
			case 'Escape':
				close();
				break;
			case 'ArrowDown':
				active = Math.min(suggestions.length - 1, active + 1);
				break;
			case 'ArrowUp':
				active = Math.max(0, active - 1);
				break;
			case 'ArrowRight': {
				// At the end of the text, → takes what is written after it.
				const end = field?.selectionStart === input.length && field?.selectionEnd === input.length;
				if (!ghost || !end) return;
				input = (input.startsWith(':') ? ':' : '') + suggestions[active].label;
				break;
			}
			case 'Tab':
				// Complete the highlighted suggestion, like k9s.
				if (suggestions[active]) input = suggestions[active].label + ' ';
				break;
			case 'Enter':
				run(suggestions[active]);
				break;
			default:
				return;
		}
		e.preventDefault();
	}
</script>

<dialog
	{@attach lightDismiss}
	class="palette"
	aria-label={t('Command palette')}
	bind:this={box}
	oncancel={(e) => {
		e.preventDefault();
		close();
	}}
>
	<div class="prompt">
		<span>:</span>
		<div class="field">
			{#if ghost}
				<span class="ghost" aria-hidden="true"><span class="typed">{input}</span>{ghost.whole ? `  → ${ghost.rest}` : ghost.rest}</span>
			{/if}
			<input
				bind:this={field}
				bind:value={input}
				{onkeydown}
				role="combobox"
				aria-label={t('Command')}
				aria-expanded="true"
				aria-controls="palette-suggestions"
				aria-autocomplete="list"
				aria-activedescendant={suggestions.length ? `palette-option-${active}` : undefined}
				placeholder={t('A kind, object or action: pods, deploy kube-system, ns default, restart…')}
				spellcheck="false"
				autocomplete="off"
			/>
		</div>
	</div>
	<ul id="palette-suggestions" role="listbox" aria-label={t('Suggestions')}>
		{#each suggestions as s, i (s.label + i)}
			<li role="presentation">
				<!-- Not mouseenter: a list that opens under a resting pointer keeps its first entry. -->
				<button
					id="palette-option-{i}"
					role="option"
					aria-selected={i === active}
					tabindex="-1"
					class:active={i === active}
					onmousemove={() => (active = i)}
					onclick={() => run(s)}
				>
					<span class="label">{s.label}</span>
					<span class="detail" class:refused={s.refused}>{s.detail}</span>
				</button>
			</li>
		{:else}
			<li class="empty" role="status">{t('No matching resource or command')}</li>
		{/each}
	</ul>
	<footer>
		<kbd>↑↓</kbd> {t('select')} <kbd>Tab</kbd> <kbd>→</kbd> {t('complete')} <kbd>Enter</kbd> {t('run')} <kbd>Esc</kbd> {t('close')}
	</footer>
</dialog>

<style>
	.palette::backdrop {
		background: rgb(0 0 0 / 25%);
	}
	.palette {
		position: fixed;
		inset: 12vh 0 auto;
		width: min(640px, calc(100vw - 32px));
		max-width: none;
		max-height: 70vh;
		margin: 0 auto;
		padding: 0;
		flex-direction: column;
		border: 1px solid var(--border);
		border-radius: 12px;
		background: var(--surface-1);
		box-shadow: var(--shadow);
		color: var(--text);
		overflow: hidden;
	}
	/* Only while open: a dialog shown as flex would show before it opens. */
	.palette[open] {
		display: flex;
	}
	.prompt {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 12px 16px;
		border-bottom: 1px solid var(--border);
		font-family: var(--mono);
		font-size: 16px;
	}
	.prompt > span {
		color: var(--accent-strong);
		font-weight: 700;
	}
	.field {
		position: relative;
		flex: 1;
		min-width: 0;
		display: flex;
	}
	/* Lies under the input, in the same font, so its text starts where the typed text ends. */
	.ghost {
		position: absolute;
		inset: 0;
		overflow: hidden;
		white-space: pre;
		color: var(--text-muted);
		opacity: 0.7;
		pointer-events: none;
		font-family: var(--mono);
		font-size: 16px;
		line-height: normal;
		display: flex;
		align-items: center;
	}
	.ghost .typed {
		color: transparent;
	}
	.prompt input {
		position: relative;
		flex: 1;
		min-width: 0;
		text-overflow: ellipsis;
		padding: 0;
		border: none;
		background: none;
		box-shadow: none;
		font-family: var(--mono);
		font-size: 16px;
	}
	/* The hint reads as a sentence, not as typed text. */
	.prompt input::placeholder {
		font-family: var(--sans);
		font-size: 14.5px;
	}
	ul {
		margin: 0;
		padding: 6px;
		list-style: none;
		overflow-y: auto;
	}
	li button {
		display: flex;
		justify-content: space-between;
		gap: 16px;
		width: 100%;
		padding: 8px 10px;
		border: none;
		border-radius: 6px;
		background: none;
		text-align: left;
	}
	li button.active {
		background: color-mix(in srgb, var(--accent) 16%, transparent);
	}
	.label {
		font-family: var(--mono);
		font-size: 13px;
	}
	.detail {
		color: var(--text-muted);
		font-size: 12px;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.detail.refused {
		color: var(--bad);
	}
	.empty {
		padding: 12px;
		color: var(--text-muted);
	}
	footer {
		padding: 8px 16px;
		border-top: 1px solid var(--border);
		font-size: 11px;
		color: var(--text-muted);
	}
	kbd {
		margin: 0 2px 0 8px;
		padding: 0 4px;
		border: 1px solid var(--border);
		border-radius: 4px;
		font-family: var(--mono);
	}
	kbd:first-child {
		margin-left: 0;
	}
	/* Rows a finger can hit on a touch screen, with text a step bigger. */
	@media (hover: none) and (pointer: coarse) {
		li button {
			align-items: center;
			min-height: 44px;
		}
		.label {
			font-size: 14.5px;
		}
		.detail {
			font-size: 13px;
		}
	}
</style>
