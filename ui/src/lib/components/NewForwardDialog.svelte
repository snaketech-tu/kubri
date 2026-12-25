<script lang="ts">
	import { lightDismiss } from '../dismiss';
	import { tick, untrack } from 'svelte';
	import { copyLines, startPortForward } from '../actions';
	import { backend, type FavoriteForward, type ObjectRef } from '../api';
	import { errorMessage } from '../format';
	import { withRememberedLocal } from '../forward-memory';
	import { cleanPath, portScheme } from '../forward-url';
	import { forwardKinds, targetKey, targetOptions } from '../forwards';
	import { t } from '../i18n';
	import { coreText } from '../i18n/errors';
	import { kubectlCommand } from '../kubectl';
	import { forwardablePorts, portsOnceLoaded, startingPort, type ForwardablePort } from '../pods';
	import { plainOptions, type SelectOption } from '../select';
	import { ALL_NAMESPACES, app, refOf } from '../state.svelte';
	import Phrase from './Phrase.svelte';
	import PortForwardFields from './PortForwardFields.svelte';
	import Select from './Select.svelte';

	let { favorite }: { favorite?: FavoriteForward } = $props();

	let box = $state<HTMLDialogElement>();
	/** The favorite being changed, kept as it was when the dialog opened. */
	const editing = untrack(() => favorite);
	/** What the dialog starts with when it changes a favorite; used up once its fields are filled. */
	let seed = untrack(() => favorite);
	/** The context the dialog opened in; it does not start a forward in another. */
	const context = untrack(() => app.cluster?.context);
	/** The kinds to list objects of. */
	const listed = untrack(() => forwardKinds(app.resources));
	/** Those, and the kind of the favorite being changed when it is another, such as a ReplicaSet. */
	const kinds = untrack(() => {
		const own = editing && app.resources.find((r) => r.group === editing.target.resource.group && r.plural === editing.target.resource.plural);
		return own && !listed.includes(own) ? [...listed, own] : listed;
	});

	let namespace = $state(
		untrack(() =>
			editing?.target.namespace ||
			(app.namespace !== ALL_NAMESPACES ? app.namespace : app.cluster?.defaultNamespace || 'default')
		)
	);
	const namespaces = $derived([...new Set([namespace, ...app.namespaces])].filter(Boolean).sort());

	/** The objects of the namespace; null while they load. */
	let options = $state.raw<SelectOption<string>[] | null>(null);
	let picked = $state('');
	let listError = $state<string | null>(null);

	let ports = $state<ForwardablePort[] | null>(null);
	let remotePort = $state<number | null>(null);
	let localPort = $state<number | null>(null);
	// k9s `portForwardAddress`, or K9S_DEFAULT_PF_ADDRESS.
	let address = $state(untrack(() => (editing ? editing.address || '127.0.0.1' : (app.k9s?.portForwardAddress ?? '127.0.0.1'))));
	let keep = $state(!!editing);
	let name = $state(editing?.name ?? '');
	let scheme = $state(editing?.scheme ?? '');
	let path = $state(editing?.path ?? '');
	/** The running forward of the favorite being changed; its local port is not taken by another. */
	const own = untrack(() => (editing ? app.favorites.running(editing) : undefined));
	/** The local port field, which takes the focus once a target is chosen: it is the one people change. */
	let localField = $state<HTMLInputElement | HTMLTextAreaElement>();
	let busy = $state(false);
	let error = $state<string | null>(null);

	const target = $derived.by((): ObjectRef | null => {
		const kind = kinds.find((k) => picked.startsWith(`${k.group}/${k.plural}/`));
		if (!kind) return null;
		return { resource: refOf(kind), namespace, name: picked.slice(kind.group.length + kind.plural.length + 2) };
	});
	const resource = $derived(target && kinds.find((k) => k.plural === target.resource.plural && k.group === target.resource.group));

	$effect(() => {
		const previous = document.activeElement as HTMLElement | null;
		// The namespace comes first, and takes the focus.
		box?.showModal();
		return () => previous?.focus();
	});

	// The objects to forward to, again for each namespace.
	$effect(() => {
		const ns = namespace;
		// Another namespace holds other objects: choose again there.
		const start = seed && (seed.target.namespace ?? '') === ns ? seed.target : null;
		picked = start ? targetKey(start) : '';
		options = null;
		listError = null;
		backend
			.call('search', { text: '', kinds: listed.map(refOf), allKinds: false, namespace: ns, labels: '', fields: [], contexts: [], limit: 2000 })
			.then((result) => {
				if (ns !== namespace) return;
				options = targetOptions(result.hits, kinds);
				// The favorite's target, even when it is gone or of a kind not listed: its ports can still be changed.
				const kind = start && kinds.find((k) => k.group === start.resource.group && k.plural === start.resource.plural);
				if (start && kind && !options.some((o) => o.value === picked)) {
					options = [{ value: picked, label: start.name, group: kind.kind }, ...options];
				}
				if (!options.length && result.problems.length) listError = coreText(result.problems[0].message);
			})
			.catch((err: unknown) => {
				if (ns !== namespace) return;
				options = [];
				listError = errorMessage(err);
			});
	});

	// The ports of the chosen object, starting with the one it asks for.
	$effect(() => {
		const chosen = target;
		ports = null;
		// A favorite's own ports first; they count as typed, so the declared ones do not replace them.
		const from = seed && chosen && targetKey(seed.target) === targetKey(chosen) ? seed : null;
		remotePort = from?.remotePort ?? null;
		// A favorite keeps its local port on another target too: it is where people reach it.
		localPort = from?.localPort ?? (editing ? untrack(() => localPort) : null);
		error = null;
		if (!chosen) return;
		if (from) seed = undefined;
		backend
			.call('getObject', { target: chosen })
			.then((obj) => {
				if (target !== chosen) return;
				ports = forwardablePorts(obj);
				// A port typed while the ports loaded stays, and so does the place someone is typing.
				const typing = localPort !== null || remotePort !== null;
				const start = withRememberedLocal(context, chosen, startingPort(obj));
				({ remote: remotePort, local: localPort } = portsOnceLoaded(start, { remote: remotePort, local: localPort }));
				if (typing) return;
				void tick().then(() => {
					localField?.focus();
					if (localField instanceof HTMLInputElement) localField.select();
				});
			})
			.catch((err: unknown) => {
				if (target !== chosen) return;
				ports = [];
				error = errorMessage(err);
			});
	});

	function close() {
		if (busy) return;
		app.dialog = null;
	}

	async function start(e?: SubmitEvent) {
		e?.preventDefault();
		// Enter pressed twice must not start a second forward.
		if (busy || !target) return;
		if (context !== app.cluster?.context || app.connecting) {
			error = t('The context changed. Close this dialog and review the targets again.');
			return;
		}
		if (!remotePort || remotePort < 1 || remotePort > 65535) {
			error = t('Pick a port between 1 and 65535');
			return;
		}
		if (localPort !== null && (localPort < 0 || localPort > 65535)) {
			error = t('Invalid local port');
			return;
		}
		if (editing) {
			await save(target, remotePort);
			return;
		}
		busy = true;
		error = null;
		const request = { target, remotePort, localPort: localPort || null, address: address.trim() || null };
		const ok = await startPortForward(request, keep, name, portScheme(ports, remotePort));
		busy = false;
		if (ok) app.dialog = null;
	}

	/** Changes the favorite: it keeps its place, and whether it starts on connect. */
	async function save(target: ObjectRef, remotePort: number) {
		if (!editing) return;
		// A favorite starts again on the same port, so it needs one.
		if (!localPort) {
			error = t('Enter the local port to start it on');
			localField?.focus();
			return;
		}
		const at = address.trim();
		busy = true;
		error = null;
		const problem = await app.favorites.edit(editing, {
			...editing,
			target: { resource: target.resource, namespace: target.namespace, name: target.name },
			name: name.trim(),
			remotePort,
			localPort,
			address: at === '127.0.0.1' ? '' : at,
			scheme: scheme || undefined,
			path: cleanPath(path) || undefined
		});
		busy = false;
		if (problem === null) app.dialog = null;
		else error = problem || null;
	}

	const kubectlNote = $derived(app.kubectlNote(context));

	/** The same as kubectl, as the fields now say. */
	const commandLine = $derived(
		target
			? kubectlCommand(context, target, { op: 'portForward', local: localPort, remote: remotePort, address: address.trim() }, app.kubeconfigOf(context))
			: null
	);

	const placeholder = $derived(
		options === null ? t('Loading…') : options.length ? t('Choose a deployment, service or pod') : t('Nothing to forward to in this namespace')
	);
</script>

<dialog
	{@attach lightDismiss}
	class="dialog"
	aria-label={editing ? t('Edit favorite') : t('Start a port-forward')}
	bind:this={box}
	oncancel={(e) => {
		e.preventDefault();
		close();
	}}
>
	<form onsubmit={start}>
		<h2>{editing ? t('Edit favorite') : t('Start a port-forward')}</h2>
		<p class="muted">
			<strong>{context ? app.prefs.contextName(context) : ''}</strong>{#if target && resource}{' · '}{resource.kind}
				<span class="mono">{namespace}/{target.name}</span>{/if}
		</p>

		<div class="pick">
			<label class="field">
				{t('Namespace')}
				<Select bind:value={namespace} options={plainOptions(namespaces)} searchable mono aria-label={t('Namespace')} />
			</label>
			<label class="field">
				{t('Target')}
				<Select
					bind:value={picked}
					options={options ?? []}
					{placeholder}
					disabled={!options?.length}
					searchable
					mono
					aria-label={t('Target')}
				/>
			</label>
		</div>
		{#if listError}<p class="error" role="alert">{listError}</p>{/if}

		{#if target && resource}
			<div class="ports">
				<PortForwardFields
					{resource}
					{target}
					{ports}
					intro={false}
					favorite={!!editing}
					ownForward={own?.id}
					bind:remotePort
					bind:localPort
					bind:address
					bind:keep
					bind:name
					bind:scheme
					bind:path
					bind:firstField={localField}
				/>
			</div>
		{/if}
		{#if commandLine && remotePort}
			<details class="command-line">
				<summary><Phrase text={t('Same as {command}')} code={{ command: 'kubectl' }} /></summary>
				<div class="command-row">
					<pre>{commandLine}</pre>
					<button type="button" class="copy" onclick={() => copyLines([commandLine])}>{t('Copy')}</button>
				</div>
				{#if kubectlNote}<p class="kubectl-note">{kubectlNote}</p>{/if}
			</details>
		{/if}
		{#if error}<p class="error" role="alert">{error}</p>{/if}

		<div class="buttons">
			<button type="button" class="secondary" disabled={busy} onclick={close}>{t('Cancel')}</button>
			<button type="submit" class="primary" disabled={busy || !target || !remotePort}>{busy ? t('Working…') : editing ? t('Save') : t('Start')}</button>
		</div>
	</form>
</dialog>

<style>
	.dialog {
		position: fixed;
		inset: 0;
		z-index: 51;
		width: min(520px, calc(100vw - 32px));
		max-height: 85dvh;
		margin: auto;
		overflow: auto;
		padding: 20px 22px;
		border: 1px solid var(--border);
		border-radius: 12px;
		background: var(--surface-1);
		box-shadow: var(--shadow);
		color: var(--text);
		outline: none;
	}
	.dialog::backdrop {
		background: rgb(16 21 34 / 45%);
	}
	h2 {
		margin: 0 0 6px;
		font-size: 17px;
	}
	p {
		margin: 0 0 10px;
	}
	.kubectl-note {
		margin: 6px 0 0;
		color: var(--text-muted);
		font-size: 12px;
	}
	.muted {
		color: var(--text-muted);
		overflow-wrap: anywhere;
	}
	.mono {
		font-family: var(--mono);
		font-size: 12.5px;
	}
	.pick {
		display: grid;
		grid-template-columns: minmax(0, 1fr) minmax(0, 1.4fr);
		gap: 10px;
	}
	.field {
		display: flex;
		flex-direction: column;
		gap: 4px;
		min-width: 0;
		margin: 10px 0;
		font-size: 13px;
		color: var(--text-muted);
	}
	.ports {
		margin-top: 6px;
		padding-top: 12px;
		border-top: 1px solid var(--border);
	}
	.error {
		color: var(--bad);
	}
	.command-line {
		margin-top: 12px;
		font-size: 12.5px;
		color: var(--text-muted);
	}
	.command-line summary {
		cursor: pointer;
	}
	.command-row {
		display: flex;
		align-items: flex-start;
		gap: 8px;
		margin-top: 6px;
	}
	.command-row pre {
		flex: 1;
		margin: 0;
		padding: 7px 9px;
		border: 1px solid var(--border);
		border-radius: 6px;
		background: var(--bg);
		color: var(--text);
		font-family: var(--mono);
		font-size: 12px;
		white-space: pre-wrap;
		word-break: break-all;
	}
	.copy {
		padding: 4px 9px;
		border: 1px solid var(--border);
		border-radius: 6px;
		background: var(--surface-1);
		font-size: 12px;
	}
	.buttons {
		display: flex;
		justify-content: flex-end;
		gap: 8px;
		margin-top: 18px;
	}
	.buttons button {
		padding: 7px 14px;
		border-radius: 7px;
	}
	.primary {
		border: 1px solid var(--accent);
		background: var(--accent);
		color: var(--on-accent);
	}
	.secondary {
		border: 1px solid var(--border);
		background: var(--surface-1);
	}
	@media (max-width: 520px) {
		.mono {
		font-family: var(--mono);
		font-size: 12.5px;
	}
	.pick {
			grid-template-columns: 1fr;
		}
	}
</style>
