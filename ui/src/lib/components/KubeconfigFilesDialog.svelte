<script lang="ts">
	import { plural, t } from '../i18n';
	import { lightDismiss } from '../dismiss';
	import { isTauri } from '@tauri-apps/api/core';
	import { untrack } from 'svelte';
	import { backend, type ClusterInfo, type ContextList, type KubeconfigFile } from '../api';
	import { errorMessage } from '../format';
	import { app } from '../state.svelte';
	import AddContextsDialog from './AddContextsDialog.svelte';
	import ClashingNames from './ClashingNames.svelte';
	import Phrase from './Phrase.svelte';

	const desktop = isTauri();

	let box = $state<HTMLDialogElement>();
	let files = $state<KubeconfigFile[] | null>(null);
	let path = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);
	// Read once: the start page in the browser opens straight to copying contexts.
	const direct = untrack(() => app.kubeconfigFilesOpen === 'copy');
	let copying = $state(direct);
	/** Files are dragged over the window. */
	let dragging = $state(false);

	$effect(() => {
		const previous = document.activeElement as HTMLElement | null;
		box?.showModal();
		void refresh();
		return () => previous?.focus();
	});

	// In the desktop app, files dropped anywhere on the window while this is open are loaded.
	$effect(() => {
		if (direct || !backend.onFileDrop) return;
		let stop: (() => void) | undefined;
		let gone = false;
		void backend
			.onFileDrop((event) => {
				if (copying) return;
				dragging = event.type === 'over';
				if (event.type === 'drop' && !busy) void load(event.paths);
			})
			.then((unlisten) => {
				if (gone) unlisten();
				else stop = unlisten;
			});
		return () => {
			gone = true;
			stop?.();
		};
	});

	function close() {
		if (!busy) app.kubeconfigFilesOpen = false;
	}

	async function refresh() {
		try {
			files = await backend.call('kubeconfigFiles');
		} catch (err) {
			error = errorMessage(err);
		}
	}

	/** Takes the new context list, and connects when Kubri had nothing to connect to yet. */
	async function done(list: ContextList, was: ClusterInfo | null) {
		await app.takeContexts(list, was);
		await shown(list.contexts.length > 0 && !was);
	}

	async function shown(connect: boolean) {
		await refresh();
		if (connect && !app.cluster && !app.connecting) void app.load();
	}

	async function load(paths: string[]) {
		if (!paths.length) return;
		busy = true;
		error = null;
		try {
			const before = new Set(app.contexts.map((c) => c.name));
			// From the start page: close, so the connection to the new contexts shows.
			const first = !before.size;
			const was = app.cluster;
			const list = await backend.addKubeconfigFiles(paths);
			const added = list.contexts.filter((c) => !before.has(c.name)).length;
			path = '';
			await done(list, was);
			app.toast(
				paths.length === 1
					? plural(added, 'Loaded the file: {n} new context', 'Loaded the file: {n} new contexts')
					: plural(added, 'Loaded {files} files: {n} new context', 'Loaded {files} files: {n} new contexts', { files: paths.length })
			);
			if (first && list.contexts.length) app.kubeconfigFilesOpen = false;
		} catch (err) {
			error = errorMessage(err);
		} finally {
			busy = false;
		}
	}

	async function choose() {
		error = null;
		try {
			await load((await backend.chooseKubeconfigFiles()) ?? []);
		} catch (err) {
			error = errorMessage(err);
		}
	}

	async function remove(file: KubeconfigFile) {
		busy = true;
		error = null;
		try {
			const was = app.cluster;
			await done(await backend.removeKubeconfigFile(file.path), was);
			app.toast(t('Kubri no longer reads {path}', { path: file.path }));
		} catch (err) {
			error = errorMessage(err);
		} finally {
			busy = false;
		}
	}

	function contextsText(file: KubeconfigFile): string {
		if (!file.contexts.length) return t('No contexts');
		const shown = file.contexts.slice(0, 6).join(', ');
		const more = file.contexts.length - 6;
		return more > 0 ? t('{shown} and {n} more', { shown, n: more }) : shown;
	}
</script>

{#if !direct}
	<dialog
		{@attach lightDismiss}
		class="dialog"
		aria-label={t('Kubeconfig files')}
		bind:this={box}
		oncancel={(e) => {
			e.preventDefault();
			close();
		}}
	>
		<h2>{t('Kubeconfig files')}</h2>
		<p class="lead">
			{#if desktop}
				{t('Kubri reads your kubeconfig as kubectl does. Load more files here: Kubri reads them where they are, so changes to them show up after a reload, and they stay loaded the next time Kubri starts. helm and k9s plugins see them too. Kubri never changes them.')}
			{:else}
				{t('These are the files kubri-server reads. To use another cluster in the browser, add its contexts from a kubeconfig file.')}
			{/if}
		</p>

		{#if files === null && !error}
			<p class="muted">{t('Reading…')}</p>
		{:else if files}
			<ul class="files">
				{#each files as file (file.path)}
					<li class:off={!!file.problem || file.missing}>
						<div class="row">
							<span class="path mono" title={file.path}>{file.path}</span>
							<span class="badge">{file.added ? t('Added in Kubri') : file.chosen ? t('Loaded in Kubri') : t('Your kubeconfig')}</span>
							{#if file.chosen && desktop}
								<button type="button" class="remove" onclick={() => remove(file)} disabled={busy} aria-label={t('Stop reading {path}', { path: file.path })}>
									{t('Remove')}
								</button>
							{/if}
						</div>
						{#if file.problem}
							<small class="problem">{file.problem}</small>
						{:else if file.missing}
							<small>{t('Does not exist, so it is skipped')}</small>
						{:else}
							<small>{contextsText(file)}</small>
							{#if file.shadowed.length}
								<small>
									{plural(file.shadowed.length, '{names} is the same as in an earlier file, so it is listed once.', '{names} are the same as in an earlier file, so they are listed once.', {
										names: file.shadowed.join(', ')
									})}
								</small>
							{/if}
							{#each Object.entries(file.renamed) as [from, to] (from)}
								<small class="renamed">
									<Phrase text={t('{from} is called {to} in Kubri, as an earlier file has another {from}.')} code={{ from, to }} />
								</small>
							{/each}
							{#if file.separated.length}
								<small>
									{plural(
										file.separated.length,
										'{names} keeps the cluster and user of this file, though an earlier file has others of the same name.',
										'{names} keep the clusters and users of this file, though an earlier file has others of the same name.',
										{ names: file.separated.join(', ') }
									)}
								</small>
							{/if}
						{/if}
					</li>
				{:else}
					<li class="muted">{t('No kubeconfig files yet.')}</li>
				{/each}
			</ul>
			<ClashingNames {files} />
		{/if}

		{#if desktop}
			<div class="drop" class:dragging role="region" aria-label={t('Drop kubeconfig files here')}>
				<span>{t('Drop kubeconfig files here, or')}</span>
				<button type="button" class="primary" onclick={choose} disabled={busy}>{t('Choose files…')}</button>
			</div>
			<form
				class="load"
				onsubmit={(e) => {
					e.preventDefault();
					void load([path]);
				}}
			>
				<input bind:value={path} placeholder={t('~/.kube/lab.yaml')} aria-label={t('Path of a kubeconfig file')} spellcheck="false" disabled={busy} />
				<button type="submit" class="secondary" disabled={busy || !path.trim()}>{t('Load')}</button>
			</form>
		{/if}
		{#if error}<p class="error" role="alert">{error}</p>{/if}
		<div class="buttons">
			{#if !desktop}
				<button type="button" class="primary" onclick={() => (copying = true)}>{t('Add contexts from a file…')}</button>
			{/if}
			<button type="button" class="secondary" onclick={close} disabled={busy}>{t('Close')}</button>
		</div>
	</dialog>
{/if}

{#if copying}
	<AddContextsDialog
		onclose={(names) => {
			copying = false;
			if (direct) app.kubeconfigFilesOpen = false;
			if (names.length) void shown(true);
		}}
	/>
{/if}

<style>
	.dialog {
		position: fixed;
		inset: 0;
		z-index: 51;
		width: min(640px, calc(100vw - 32px));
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
	.lead,
	.muted {
		margin: 0 0 14px;
		color: var(--text-muted);
		font-size: 13px;
	}
	.files {
		display: grid;
		gap: 6px;
		margin: 0 0 14px;
		padding: 0;
		list-style: none;
	}
	.files li {
		display: grid;
		gap: 3px;
		padding: 8px 10px;
		border: 1px solid var(--border);
		border-radius: 8px;
		font-size: 13px;
	}
	.files li.off {
		opacity: 0.8;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 8px;
		min-width: 0;
	}
	.path {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.badge {
		flex: none;
		padding: 1px 7px;
		border-radius: 999px;
		background: var(--surface-2);
		color: var(--text-muted);
		font-size: 11px;
	}
	.remove {
		flex: none;
		padding: 3px 9px;
		border: 1px solid var(--border);
		border-radius: 6px;
		background: var(--surface-1);
		font-size: 12px;
	}
	.remove:hover:not(:disabled) {
		border-color: var(--bad);
		color: var(--bad);
	}
	small {
		color: var(--text-muted);
		font-size: 12px;
		overflow-wrap: anywhere;
	}
	.mono {
		font-family: var(--mono);
		font-size: 12px;
	}
	.problem {
		color: var(--bad);
	}
	.renamed :global(code) {
		font-family: var(--mono);
	}
	.drop {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: center;
		gap: 10px;
		margin: 0 0 10px;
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
	.drop button {
		padding: 8px 14px;
		border-radius: 8px;
		white-space: nowrap;
	}
	.load {
		display: flex;
		gap: 8px;
	}
	.load input {
		flex: 1;
		min-width: 0;
		padding: 7px 9px;
		border: 1px solid var(--border);
		border-radius: 8px;
		background: var(--surface-1);
		color: var(--text);
		font-family: var(--mono);
		font-size: 12px;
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
	.buttons button,
	.load button {
		padding: 8px 14px;
		border-radius: 8px;
		white-space: nowrap;
	}
	.primary {
		border: 1px solid var(--accent);
		background: var(--accent);
		color: var(--on-accent);
	}
	.primary:disabled,
	.secondary:disabled {
		opacity: 0.6;
	}
	.secondary {
		border: 1px solid var(--border);
		background: var(--surface-1);
	}
	@media (max-width: 520px) {
		.load {
			flex-wrap: wrap;
		}
		.load input {
			flex-basis: 100%;
		}
	}
</style>
