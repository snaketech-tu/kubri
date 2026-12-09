<script lang="ts">
	import { tick } from 'svelte';
	import { t } from '../i18n';
	import { app } from '../state.svelte';
	import Icon from './Icon.svelte';

	let stack = $state<HTMLDivElement>();
	let hovered = $state(false);
	let focused = $state(false);

	// The messages wait while the pointer or the focus is on them.
	$effect(() => {
		app.holdToasts(hovered || focused);
	});

	// Gone with the last message, the pointer and focus may never say they left.
	$effect(() => {
		if (app.toasts.length) return;
		hovered = false;
		focused = false;
	});

	/**
	 * Keeps the messages in the topmost modal dialog while one is open, and back in their place
	 * after: a modal dialog covers the page and makes it inert, even a popover over it, so the
	 * messages could be neither seen in full nor hovered or closed. Moving them takes no focus.
	 */
	function inModal(el: HTMLDivElement) {
		const home = el.parentNode;
		const place = () => {
			const modal = [...document.querySelectorAll('dialog[open]')].findLast((d) => d.matches(':modal'));
			const target = modal ?? home;
			if (target && el.parentNode !== target) target.appendChild(el);
		};
		// Dialogs open, close and go away with the components that show them.
		const observer = new MutationObserver(place);
		observer.observe(document.body, { subtree: true, childList: true, attributeFilter: ['open'] });
		place();
		return () => {
			observer.disconnect();
			if (home && el.parentNode !== home) home.appendChild(el);
		};
	}

	async function dismiss(id: number) {
		app.dismissToast(id);
		await tick();
		focused = !!stack?.contains(document.activeElement);
	}
</script>

<!-- A log reads out new messages when there is a pause; errors interrupt as alerts. -->
<div
	class="toasts"
	role="log"
	aria-live="polite"
	bind:this={stack}
	{@attach inModal}
	onpointerenter={() => (hovered = true)}
	onpointerleave={() => (hovered = false)}
	onfocusin={() => (focused = true)}
	onfocusout={(e) => (focused = !!stack?.contains(e.relatedTarget as Node | null))}
>
	{#each app.toasts as toast (toast.id)}
		<div class="toast {toast.tone}" role={toast.tone === 'bad' ? 'alert' : undefined}>
			<span class="text">{toast.text}</span>
			<button class="close" onclick={() => void dismiss(toast.id)} aria-label={t('Dismiss')} title={t('Dismiss')}>
				<Icon name="close" size={14} />
			</button>
		</div>
	{/each}
</div>

<style>
	/*
	 * Centered above the status bar: clear of the actions at the top of the inspector, the buttons
	 * at the right of lists and the log's "↓ Latest" at its bottom right.
	 */
	.toasts {
		position: fixed;
		left: 0;
		right: 0;
		bottom: calc(40px + env(safe-area-inset-bottom));
		z-index: 60;
		display: flex;
		flex-direction: column;
		gap: 8px;
		width: fit-content;
		max-width: min(420px, calc(100vw - 32px));
		margin-inline: auto;
	}
	.toast {
		display: flex;
		align-items: flex-start;
		gap: 8px;
		padding: 10px 8px 10px 14px;
		border-radius: 8px;
		border-left: 4px solid var(--ok);
		background: var(--surface-1);
		box-shadow: var(--shadow);
		color: var(--text);
		font-size: 13px;
	}
	.toast.bad {
		border-left-color: var(--bad);
	}
	.text {
		flex: 1;
		min-width: 0;
		overflow-wrap: anywhere;
	}
	.close {
		display: grid;
		place-items: center;
		flex: none;
		width: 22px;
		height: 22px;
		margin: -2px 0;
		padding: 0;
		border: none;
		border-radius: 5px;
		background: none;
		color: var(--text-muted);
	}
	.close:hover {
		background: var(--surface-2);
		color: var(--text);
	}
	/* Below the one-line header of a narrow window, across its width. */
	@media (max-width: 720px) {
		.toasts {
			top: calc(56px + env(safe-area-inset-top));
			bottom: auto;
			left: calc(8px + env(safe-area-inset-left));
			right: calc(8px + env(safe-area-inset-right));
			width: auto;
			max-width: none;
			margin-inline: 0;
		}
	}
	/* A close button a finger can hit, below the taller header of a touch screen. */
	@media (hover: none) and (pointer: coarse) {
		.close {
			width: 44px;
			height: 44px;
			margin: -10px -4px -10px 0;
		}
	}
	@media (max-width: 720px) and (hover: none) and (pointer: coarse) {
		.toasts {
			top: calc(64px + env(safe-area-inset-top));
		}
	}
</style>
