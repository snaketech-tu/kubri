<script lang="ts">
	import { tick, untrack } from 'svelte';
	import { lightDismiss } from '../dismiss';
	import { backend, type FavoriteForward, type KubeObject, type ObjectRef } from '../api';
	import { errorMessage } from '../format';
	import {
		assignPorts,
		entriesOf,
		fewAtATime,
		forwardKind,
		parseImport,
		pickPorts,
		refOfKind,
		remotePortOf,
		type ForwardEntry,
		type ImportProblem,
		type PortConflict
	} from '../forward-import';
	import { appliedSync, missingFrom, portPlan, removedByDefault, synced, usableRow, type FileFavorite, type SyncField } from '../forward-sync';
	import { plural, t } from '../i18n';
	import { coreText } from '../i18n/errors';
	import { plainOptions } from '../select';
	import { ALL_NAMESPACES, app, favoriteKey, favoriteLabel, sameResource, type Dialog } from '../state.svelte';
	import Icon from './Icon.svelte';
	import Phrase from './Phrase.svelte';
	import Select from './Select.svelte';

	let { dialog }: { dialog: Extract<Dialog, { kind: 'addFavorites' }> } = $props();

	let box = $state<HTMLDialogElement>();
	let picker = $state<HTMLInputElement>();
	/** The context the dialog opened in; favorites are kept for it only. */
	const context = untrack(() => app.cluster?.context);
	const defaultNamespace = untrack(() => app.cluster?.defaultNamespace || 'default');

	let step = $state<'source' | 'plan'>('source');
	let text = $state('');
	let source = $state('');
	let dragging = $state(false);
	let skipped = $state<ImportProblem[]>([]);

	let namespace = $state(
		untrack(() => dialog.namespace ?? (app.namespace !== ALL_NAMESPACES ? app.namespace : defaultNamespace))
	);
	const namespaces = $derived([...new Set([namespace, ...app.namespaces])].filter(Boolean).sort());
	let labels = $state('');
	/** Taking every Service of a namespace: metrics, debug and health ports too. */
	let noise = $state(false);
	/** Taking every Service of a namespace: only ports with these names, such as `http, grpc`. */
	let portNames = $state('');
	/** A favorites file read again: favorites it changes and no longer has are shown too. */
	let sync = $state(false);

	/** A favorite to keep, as checked against the cluster. */
	interface Row {
		key: string;
		entry: ForwardEntry;
		target: ObjectRef | null;
		remote: number | null;
		/** Why it cannot be kept as it is: no such object or port. */
		problem: string | null;
		/** A favorite with this target and port is kept already, as the file has it. */
		kept: boolean;
		/** The favorite kept already that the file changes, and what it changes. */
		old: FavoriteForward | null;
		changed: SyncField[];
		/** The local port, as given, typed or chosen. */
		local: number | null;
		chosen: boolean;
		conflict: PortConflict | null;
		keep: boolean;
	}
	let rows = $state<Row[]>([]);
	/** Favorites the file read again no longer has, and whether to remove each. */
	let removals = $state<{ favorite: FavoriteForward; remove: boolean }[]>([]);
	let startOnConnect = $state(false);
	let startNow = $state(true);
	let busy = $state<string | null>(null);
	let error = $state<string | null>(null);
	/** Ports found in use, by listen address, so planning again does not ask for them twice. */
	const inUse = new Map<string, Set<number>>();

	$effect(() => {
		const previous = document.activeElement as HTMLElement | null;
		box?.showModal();
		return () => previous?.focus();
	});

	// Opened on chosen objects, a namespace or a file: straight to the plan.
	$effect(() => {
		untrack(() => {
			if (dialog.targets?.length) void fromObjects(dialog.targets);
			else if (dialog.entries?.length) void plan(dialog.entries);
			else if (dialog.namespace) void fromNamespace();
			else if (dialog.file) void fromFile(dialog.file);
		});
	});

	let saving = $state(false);

	function close() {
		if (!saving) app.dialog = null;
	}

	const sameContext = () => context && context === app.cluster?.context && !app.connecting;

	async function load(targets: ObjectRef[]): Promise<Map<string, KubeObject | string>> {
		const found = new Map<string, KubeObject | string>();
		await fewAtATime(targets, async (target) => {
			try {
				found.set(objectKey(target), await backend.call('getObject', { target: { ...target, context } }));
			} catch (err) {
				found.set(objectKey(target), errorMessage(err));
			}
		});
		return found;
	}

	const objectKey = (target: ObjectRef) => `${target.resource.group}/${target.resource.plural}/${target.namespace ?? ''}/${target.name}`;

	/** Plans a favorite for each TCP port of `targets`; from a namespace, only the ports `pick` leaves. */
	async function fromObjects(targets: ObjectRef[], pick?: { noise: boolean; names: string }) {
		busy = t('Checking…');
		error = null;
		const objects = await load(targets);
		const all = entriesOf(
			targets.flatMap((target) => {
				const object = objects.get(objectKey(target));
				const kind = forwardKind(target.resource.plural);
				return object && typeof object !== 'string' && kind ? [{ kind, object }] : [];
			})
		);
		const entries = pick ? pickPorts(all, pick) : all;
		busy = null;
		if (!entries.length) {
			error = all.length
				? t('No port is left: include metrics, debug and health ports, or change the port names.')
				: targets.length === 1
					? t('{name} declares no TCP port. Start a port-forward to it and keep it as a favorite instead.', { name: targets[0].name })
					: t('None of them declares a TCP port.');
			return;
		}
		await plan(entries, objects);
	}

	async function fromNamespace() {
		const services = refOfKind(app.resources, 'services');
		if (!services) return;
		busy = t('Checking…');
		error = null;
		sync = false;
		try {
			const ns = namespace;
			const result = await backend.call('search', { text: '', kinds: [services], allKinds: false, namespace: ns, labels: labels.trim(), fields: [], contexts: [], limit: 2000 });
			if (ns !== namespace) return;
			if (!result.hits.length) {
				busy = null;
				error = result.problems.length
					? coreText(result.problems[0].message)
					: labels.trim()
						? t('No Service in {namespace} has the labels {labels}.', { namespace: ns, labels: labels.trim() })
						: t('{namespace} has no Services.', { namespace: ns });
				return;
			}
			await fromObjects(
				result.hits.map((h) => h.object),
				{ noise, names: portNames }
			);
		} catch (err) {
			busy = null;
			error = errorMessage(err);
		}
	}

	async function fromText() {
		const result = parseImport(text);
		error = null;
		if (result.format === 'none') {
			error = t('There are no kubectl port-forward commands or favorites in this text.');
			return;
		}
		skipped = result.problems;
		if (!result.entries.length) {
			error = t('None of it could be read. See below why.');
			return;
		}
		// A favorites file is the list a team keeps: read again, it also changes and removes.
		sync = result.format === 'file';
		await plan(result.entries);
	}

	async function read(file: File | undefined) {
		if (!file) return;
		error = null;
		if (file.size > 1024 * 1024) {
			error = t('{name} is too large for a list of port-forwards.', { name: file.name });
			return;
		}
		text = await file.text();
		source = file.name;
	}

	/** A file chosen with Import favorites: read and checked at once. */
	async function fromFile(file: File) {
		await read(file);
		if (!error && text.trim()) await fromText();
	}

	/** Checks the entries against the cluster, leaves out ones listed twice, and gives each a local port. */
	async function plan(entries: ForwardEntry[], loaded?: Map<string, KubeObject | string>) {
		busy = t('Checking…');
		error = null;
		const kept = app.prefs.contextSettingsOf(context ?? '').forwards ?? [];
		const made = entries.map((entry): Row => {
			const resource = refOfKind(app.resources, entry.kind);
			const target = resource ? { resource, namespace: entry.namespace ?? defaultNamespace, name: entry.name } : null;
			return {
				key: '',
				entry,
				target,
				remote: typeof entry.remote === 'number' ? entry.remote : null,
				problem: resource ? null : t('The cluster does not serve {kind}', { kind: entry.kind }),
				kept: false,
				old: null,
				changed: [],
				local: entry.local,
				chosen: false,
				conflict: null,
				keep: true
			};
		});
		const objects = loaded ?? (await load(made.flatMap((r) => (r.target ? [r.target] : []))));
		const seen = new Set<string>();
		const out: Row[] = [];
		for (const row of made) {
			if (row.target && !row.problem) {
				const object = objects.get(objectKey(row.target));
				if (typeof object === 'string' || !object) {
					row.problem = object ?? t('not found');
				} else {
					const port = remotePortOf(row.entry, object);
					if (typeof port === 'string') row.problem = port;
					else row.remote = port;
				}
			}
			row.key = `${row.target ? objectKey(row.target) : `${row.entry.kind}/${row.entry.name}`}:${row.remote ?? row.entry.remote}`;
			if (seen.has(row.key)) continue;
			seen.add(row.key);
			compare(row, kept);
			out.push(row);
		}
		removals = sync ? removed(kept, out) : [];
		if (!sameContext()) {
			busy = null;
			error = t('The context changed. Close this dialog and review the targets again.');
			return;
		}
		rows = out;
		step = 'plan';
		await (settling = settlePorts());
		busy = null;
		await tick();
		box?.querySelector<HTMLElement>('.plan input')?.focus();
	}

	/** Marks a row whose target and port is a favorite already, and from a file what the file changes in it. */
	function compare(row: Row, kept: FavoriteForward[]) {
		const file = fileOf(row);
		const old = file ? kept.find((f) => sameObject(f.target, file.target) && f.remotePort === file.remotePort) : undefined;
		const change = old && file && sync && !row.problem ? synced(old, file) : null;
		if (old && change?.changed.length) {
			row.old = old;
			row.changed = change.changed;
			row.local = change.favorite.localPort;
		}
		row.kept = !!old && !row.old;
		row.keep = !row.problem && !row.kept;
	}

	/** What the file, or the commands, say of a row; null until the cluster has its target and port. */
	function fileOf(row: Row): FileFavorite | null {
		const { entry, target, remote } = row;
		if (!target || remote === null) return null;
		return {
			target,
			remotePort: remote,
			name: entry.label,
			localPort: entry.local,
			address: entry.address,
			startOnConnect: entry.startOnConnect,
			group: entry.group,
			env: entry.env,
			scheme: entry.scheme,
			path: entry.path
		};
	}

	/**
	 * The favorites the file no longer has, to remove: checked when the file has their stack. One
	 * whose target the file names with a port the cluster does not know stays out of it.
	 */
	function removed(kept: FavoriteForward[], planned: Row[]) {
		const files = planned.flatMap((r) => fileOf(r) ?? []);
		const unsure = planned.flatMap((r) => (r.target && r.remote === null ? [r.target] : []));
		return missingFrom(kept, files)
			.filter((f) => !unsure.some((target) => sameObject(target, f.target)))
			.map((favorite) => ({ favorite, remove: removedByDefault(favorite, files) }));
	}

	function sameObject(a: ObjectRef, b: ObjectRef) {
		return sameResource(a.resource, b.resource) && (a.namespace ?? null) === (b.namespace ?? null) && a.name === b.name;
	}

	/** Rows that can be kept. */
	const open = usableRow;

	/**
	 * Gives every checked row a local port: the one given or typed, else a free one. Ports
	 * something listens on are asked for until the chosen ones are all free.
	 */
	async function settlePorts() {
		const kept = app.prefs.contextSettingsOf(context ?? '').forwards ?? [];
		const removed = removals.filter((r) => r.remove).map((r) => r.favorite);
		const { planned, taken: favorites } = portPlan(rows, kept, removed);
		// An unchecked row is in nobody's way.
		for (const r of rows) if (!planned.includes(r)) r.conflict = null;
		for (let round = 0; round < 6; round++) {
			const busyPorts = planned.flatMap((r) => [...(inUse.get(r.entry.address) ?? [])]);
			const ports = assignPorts(
				planned.map((r) => ({ remote: r.remote!, local: r.chosen ? null : r.local, key: r.key })),
				favorites,
				busyPorts
			);
			planned.forEach((r, i) => {
				r.local = ports[i].local;
				r.chosen = ports[i].chosen;
				r.conflict = ports[i].conflict;
			});
			// Ask about the ports not asked about yet, by listen address.
			const fresh = new Map<string, number[]>();
			for (const r of planned) {
				const known = inUse.get(r.entry.address) ?? new Set();
				if (r.local !== null && !known.has(r.local)) fresh.set(r.entry.address, [...(fresh.get(r.entry.address) ?? []), r.local]);
			}
			let found = false;
			for (const [address, list] of fresh) {
				const known = inUse.get(address) ?? new Set<number>();
				inUse.set(address, known);
				let taken: number[] = [];
				try {
					taken = await backend.call('portsInUse', { address: address || null, ports: list });
				} catch {
					// Not knowing is no reason to stop: the port is checked again when it starts.
				}
				// A forward Kubri runs to the same place is this favorite, not something in its way.
				const own = (port: number) =>
					app.forwards.some(
						(f) =>
							f.context === context &&
							f.localPort === port &&
							planned.some((r) => r.local === port && r.remote === f.remotePort && !!r.target && sameObject(r.target, f.target))
					);
				for (const port of taken) {
					if (own(port)) continue;
					known.add(port);
					found = true;
				}
			}
			if (!found) break;
		}
		rows = [...rows];
	}

	/** The last check of the ports, which keeping waits for. */
	let settling: Promise<void> = Promise.resolve();

	/** A typed port stays as it is typed; it is checked once the field is left. */
	function typed(row: Row, value: string) {
		const n = Number(value);
		row.local = value.trim() && Number.isInteger(n) && n >= 1 && n <= 65535 ? n : null;
		row.chosen = false;
	}

	/** Checks the ports again; an empty or wrong port lets Kubri choose one. */
	function changed(row: Row) {
		if (row.local === null) row.chosen = true;
		settling = settlePorts();
	}

	const keeping = $derived(rows.filter((r) => r.keep && open(r)));
	const removing = $derived(removals.filter((r) => r.remove).map((r) => r.favorite));
	/** Two favorites on one port cannot run at once: that is fixed first. */
	const blocking = $derived(keeping.filter((r) => r.conflict === 'twice' || r.conflict === 'favorite' || r.local === null));
	const all = $derived(rows.filter(open));

	/** A file read again, in parts: what it adds, changes and has as it is. */
	const added = $derived(rows.filter((r) => !r.old && !r.kept));
	const updated = $derived(rows.filter((r) => r.old));
	const unchanged = $derived(rows.filter((r) => r.kept));
	let showUnchanged = $state(false);
	const sections = $derived([
		{ title: t('New'), rows: added },
		{ title: t('Changed'), rows: updated }
	]);

	const title = $derived.by(() => {
		if (sync && step === 'plan') return source ? t('Update favorites from {file}', { file: source }) : t('Update favorites');
		return dialog.file ? t('Import favorites') : t('Add port-forward favorites');
	});

	/** How much a file read again adds, changes, leaves and no longer has. */
	const summary = $derived(
		[
			plural(added.length, '{n} new', '{n} new'),
			plural(updated.length, '{n} changed', '{n} changed'),
			plural(unchanged.length, '{n} unchanged', '{n} unchanged'),
			plural(removals.length, '{n} no longer in the file', '{n} no longer in the file')
		].join(' · ')
	);

	function conflictText(c: PortConflict): string {
		switch (c) {
			case 'twice':
				return t('Another line uses this port too');
			case 'favorite':
				return t('A favorite uses this port already');
			case 'inUse':
				return t('Something listens on this port now');
		}
	}

	async function keepAll() {
		// A port typed and then Keep clicked is checked first.
		await settling;
		if (busy || !(keeping.length || removing.length) || blocking.length) return;
		if (!sameContext()) {
			error = t('The context changed. Close this dialog and review the targets again.');
			return;
		}
		busy = t('Saving…');
		saving = true;
		const favorites = keeping.flatMap((r) => (r.old ? [] : favoriteOf(r)));
		const changes = keeping.flatMap(changeOf);
		const kept = app.prefs.contextSettingsOf(context ?? '').forwards;
		const saved = sync
			? await app.favorites.replace(appliedSync(kept, { changed: changes, removed: removing, added: favorites }))
			: await app.favorites.add(favorites);
		busy = null;
		saving = false;
		if (!saved) return;
		app.dialog = null;
		app.toast(
			sync
				? plural(favorites.length + changes.length + removing.length, 'Applied {n} change to the favorites', 'Applied {n} changes to the favorites')
				: plural(favorites.length, 'Kept {n} port-forward favorite', 'Kept {n} port-forward favorites')
		);
		if (sync && changes.length) await app.favorites.startMovedAgain(changes);
		if (startNow && favorites.length) await app.favorites.switchAll(favorites, true);
	}

	/** The favorite a new row keeps, once it has its target, port and local port. */
	function favoriteOf(r: Row): FavoriteForward[] {
		const file = fileOf(r);
		if (!file || r.local === null) return [];
		const { group, env } = r.entry;
		const startsOnConnect = r.entry.startOnConnect ?? startOnConnect;
		return [
			{
				...file,
				localPort: r.local,
				startOnConnect: startsOnConnect,
				group: group || undefined,
				env: env || undefined,
				scheme: file.scheme || undefined,
				path: file.path || undefined
			}
		];
	}

	/** A favorite kept already and what it becomes, for a row of a file that changes it. */
	function changeOf(r: Row): [FavoriteForward, FavoriteForward][] {
		const file = fileOf(r);
		if (!r.old || !file || r.local === null) return [];
		return [[r.old, { ...synced(r.old, file).favorite, localPort: r.local }]];
	}

	/** What a file changes in a favorite kept already, one field at a time. */
	function changeText(row: Row, field: SyncField): string {
		const old = row.old;
		const file = fileOf(row);
		if (!old || !file) return '';
		const now = synced(old, file).favorite;
		const shown = (value: string | number | boolean | undefined) =>
			typeof value === 'boolean' ? (value ? t('on') : t('off')) : value === undefined || value === '' ? t('none') : String(value);
		const values = { old: shown(old[field]), new: shown(field === 'localPort' ? (row.local ?? now.localPort) : now[field]) };
		switch (field) {
			case 'name':
				return t('Name: {old} → {new}', values);
			case 'localPort':
				return t('Local port: {old} → {new}', values);
			case 'address':
				return t('Address: {old} → {new}', values);
			case 'startOnConnect':
				return t('Start on connect: {old} → {new}', values);
			case 'group':
				return t('Group: {old} → {new}', values);
			case 'env':
				return t('Variable name: {old} → {new}', values);
			case 'scheme':
				return t('Open as: {old} → {new}', values);
			case 'path':
				return t('Path: {old} → {new}', values);
		}
	}

	function label(r: Row) {
		return `${r.target?.resource.plural ?? r.entry.kind}/${r.entry.name}`;
	}
</script>

{#snippet planRow(row: Row)}
	{@const usable = open(row)}
	<div class="row" class:off={!usable || !row.keep}>
		<input
			type="checkbox"
			bind:checked={row.keep}
			onchange={() => (settling = settlePorts())}
			disabled={!usable}
			aria-label={row.old ? t('Change {name}', { name: label(row) }) : t('Keep {name}', { name: label(row) })}
		/>
		<div class="what">
			{#if row.entry.label}<strong>{row.entry.label}</strong>{/if}
			<span class="mono">{label(row)}</span>
			<small>
				{row.target?.namespace ?? row.entry.namespace ?? defaultNamespace}{row.entry.context && row.entry.context !== context
					? ` · ${t('from context {name}', { name: row.entry.context })}`
					: ''}
			</small>
			{#if row.problem}
				<small class="problem">{row.problem}</small>
			{:else if row.kept}
				<small>{t('A favorite already')}</small>
			{:else if row.old}
				{#each row.changed as field (field)}<small class="change">{changeText(row, field)}</small>{/each}
			{/if}
			{#if !row.problem && !row.kept && row.conflict}
				<small class={row.conflict === 'inUse' ? 'warn' : 'problem'}>{conflictText(row.conflict)}</small>
			{/if}
		</div>
		<span class="port mono">{row.remote ?? row.entry.remote}</span>
		<span class="local">
			{#if usable}
				<input
					type="number"
					min="1"
					max="65535"
					class="mono"
					class:chosen={row.chosen}
					value={row.local ?? ''}
					aria-label={t('Local port for {name}', { name: label(row) })}
					title={row.chosen ? t('Chosen by Kubri') : ''}
					oninput={(e) => typed(row, e.currentTarget.value)}
					onchange={() => changed(row)}
				/>
			{/if}
		</span>
	</div>
{/snippet}

<dialog
	{@attach lightDismiss}
	class="dialog"
	class:wide={step === 'plan'}
	aria-label={title}
	aria-busy={!!busy}
	bind:this={box}
	oncancel={(e) => {
		e.preventDefault();
		close();
	}}
>
	<h2>{title}</h2>
	{#if step === 'source'}
		<p class="lead">
			{t('Paste kubectl port-forward commands, a script with them, or a favorites file. Kubri checks each target and gives it a free local port before it keeps them.')}
		</p>
		<div
			class="drop"
			class:dragging
			role="region"
			aria-label={t('Drop a file here')}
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
			<span>{t('Drop a script or favorites file here, or')}</span>
			<button type="button" class="btn" onclick={() => picker?.click()}>{t('Choose file…')}</button>
			<input bind:this={picker} type="file" hidden onchange={(e) => read(e.currentTarget.files?.[0])} />
		</div>
		<label class="paste">
			<span>{source ? t('Or paste it (from {source})', { source }) : t('Or paste it')}</span>
			<textarea
				bind:value={text}
				rows="6"
				spellcheck="false"
				placeholder={'kubectl -n shop port-forward svc/api 8081:80 &\nkubectl -n shop port-forward deploy/web 3000'}
				oninput={() => (source = '')}
			></textarea>
		</label>
		{#if skipped.length}
			<details class="skipped" open>
				<summary>{plural(skipped.length, '{n} line was left out', '{n} lines were left out')}</summary>
				<ul>
					{#each skipped as p (`${p.at}:${p.text}`)}
						<li><span class="mono">{p.at}: {p.text}</span> <span class="why">{p.reason}</span></li>
					{/each}
				</ul>
			</details>
		{/if}

		<h3>{t('Or every Service in a namespace')}</h3>
		<div class="namespace">
			<label class="field">
				{t('Namespace')}
				<Select bind:value={namespace} options={plainOptions(namespaces)} searchable mono aria-label={t('Namespace')} />
			</label>
			<label class="field">
				{t('With labels (optional)')}
				<input bind:value={labels} placeholder="tier=backend" spellcheck="false" class="mono" />
			</label>
			<button type="button" class="btn" onclick={fromNamespace} disabled={!!busy || !namespace}>{t('Take its Services')}</button>
		</div>
		<div class="namespace-options">
			<label class="field">
				{t('Only ports named (optional)')}
				<input bind:value={portNames} placeholder="http, grpc" spellcheck="false" class="mono" />
			</label>
			<label class="check" title={t('Ports named like metrics, prometheus, pprof, debug, health or admin are left out unless this is on')}>
				<input type="checkbox" bind:checked={noise} />
				{t('Include metrics, debug and health ports')}
			</label>
		</div>
		{#if error}<p class="error" role="alert">{error}</p>{/if}
		<div class="buttons">
			<button type="button" class="secondary" onclick={close}>{t('Cancel')}</button>
			<button type="button" class="primary" onclick={fromText} disabled={!!busy || !text.trim()}>{busy ?? t('Next')}</button>
		</div>
	{:else}
		<p class="lead">
			<Phrase
				text={t('For {context}. Kubri chose the local ports that are not given: the same as the target where it is free, else the target plus 10000, else one from 20000 up that is always the same for this target, so teammates get the same ports. Change any of them here.')}
				strong={{ context: context ? app.prefs.contextName(context) : '' }}
			/>
		</p>
		{#if sync}
			<p class="lead">{t('The file is read as the list your team keeps. Nothing changes until you apply. Favorites in a group the file has are removed when the file no longer has them; check others to remove them too.')}</p>
			<p class="summary">{summary}</p>
		{/if}
		{#if skipped.length}
			<p class="note">{plural(skipped.length, '{n} line was left out', '{n} lines were left out')}</p>
		{/if}
		<div class="plan" role="group" aria-label={t('Port-forwards to keep')}>
			<label class="row head">
				<input
					type="checkbox"
					checked={all.length > 0 && all.every((r) => r.keep)}
					indeterminate={all.some((r) => r.keep) && !all.every((r) => r.keep)}
					disabled={!all.length}
					onchange={(e) => {
						const on = e.currentTarget.checked;
						for (const r of all) r.keep = on;
						settling = settlePorts();
					}}
				/>
				<span>{t('Target')}</span>
				<span class="port">{t('Port')}</span>
				<span class="local">{t('Local port')}</span>
			</label>
			{#if sync}
				{#each sections as section (section.title)}
					{#if section.rows.length}
						<div class="section">{section.title} <span class="count">{section.rows.length}</span></div>
						{#each section.rows as row (row.key)}{@render planRow(row)}{/each}
					{/if}
				{/each}
				{#if unchanged.length}
					<button type="button" class="section fold" aria-expanded={showUnchanged} onclick={() => (showUnchanged = !showUnchanged)}>
						<span class="chevron" class:opened={showUnchanged} aria-hidden="true"><Icon name="chevron" size={14} /></span>
						{t('Unchanged')} <span class="count">{unchanged.length}</span>
					</button>
					{#if showUnchanged}
						{#each unchanged as row (row.key)}{@render planRow(row)}{/each}
					{/if}
				{/if}
			{:else}
				{#each rows as row (row.key)}{@render planRow(row)}{/each}
			{/if}
		</div>
		{#if removals.length}
			<div class="plan removals" role="group" aria-label={t('No longer in the file')}>
				<div class="section">{t('No longer in the file')} <span class="count">{removals.length}</span></div>
				{#each removals as r (favoriteKey(r.favorite))}
					<label class="row" class:off={!r.remove}>
						<input type="checkbox" bind:checked={r.remove} onchange={() => (settling = settlePorts())} aria-label={t('Remove {name}', { name: favoriteLabel(r.favorite) })} />
						<span class="what">
							<span>{favoriteLabel(r.favorite)}</span>
							<small>{r.favorite.group ? t('Group {name}', { name: r.favorite.group }) : (r.favorite.target.namespace ?? '')} · {t('Remove')}</small>
						</span>
					</label>
				{/each}
			</div>
		{/if}
		{#if !all.length && !removals.length}
			<p class="note">{t('Nothing new to keep: each is a favorite already or cannot be forwarded to.')}</p>
		{/if}
		<div class="options">
			<label class="check">
				<input type="checkbox" bind:checked={startNow} />
				{t('Start them now')}
			</label>
			<label class="check" title={t('Start them whenever Kubri connects to this context')}>
				<input type="checkbox" bind:checked={startOnConnect} />
				{t('Start on connect')}
			</label>
		</div>
		{#if error}<p class="error" role="alert">{error}</p>{/if}
		<div class="buttons">
			{#if !dialog.targets?.length && !dialog.namespace && !dialog.entries?.length}
				<button type="button" class="secondary back" onclick={() => (step = 'source')} disabled={!!busy}>{t('Back')}</button>
			{/if}
			<button type="button" class="secondary" onclick={close}>{t('Cancel')}</button>
			<button
				type="button"
				class="primary"
				onclick={keepAll}
				disabled={!!busy || !(keeping.length || removing.length) || blocking.length > 0}
				title={blocking.length ? t('Give each a port of its own first') : ''}
			>
				{busy ??
					(sync
						? plural(keeping.length + removing.length, 'Apply {n} change', 'Apply {n} changes')
						: plural(keeping.length, 'Keep {n} favorite', 'Keep {n} favorites'))}
			</button>
		</div>
	{/if}
	{#if busy && step === 'source'}<p class="status" role="status">{busy}</p>{/if}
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
	.dialog.wide {
		width: min(760px, calc(100vw - 32px));
	}
	.dialog::backdrop {
		background: rgb(16 21 34 / 45%);
	}
	h2 {
		margin: 0 0 6px;
		font-size: 17px;
	}
	h3 {
		margin: 18px 0 8px;
		font-size: 13px;
	}
	.lead {
		margin: 0 0 14px;
		color: var(--text-muted);
		font-size: 13px;
	}
	.lead :global(strong) {
		color: var(--text);
	}
	.drop {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: center;
		gap: 10px;
		padding: 16px;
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
	.mono {
		font-family: var(--mono);
	}
	.skipped {
		margin-top: 10px;
		font-size: 12px;
	}
	.skipped summary {
		color: var(--warn);
		cursor: pointer;
	}
	.skipped ul {
		margin: 6px 0 0;
		padding-left: 18px;
	}
	.skipped li {
		overflow-wrap: anywhere;
	}
	.why {
		color: var(--text-muted);
	}
	.namespace {
		display: grid;
		grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) auto;
		align-items: end;
		gap: 10px;
	}
	@media (max-width: 560px) {
		.namespace {
			grid-template-columns: 1fr;
		}
	}
	.namespace-options {
		display: flex;
		flex-wrap: wrap;
		align-items: end;
		gap: 10px 18px;
		margin-top: 10px;
	}
	.namespace-options .field {
		flex: 1 1 200px;
	}
	.removals {
		margin-top: 10px;
	}
	.removals .row {
		grid-template-columns: auto minmax(0, 1fr);
	}
	.summary {
		margin: 0 0 10px;
		font-size: 13px;
		font-weight: 600;
	}
	.section {
		display: flex;
		align-items: center;
		gap: 6px;
		padding: 6px 10px;
		border: none;
		border-top: 1px solid var(--border);
		background: var(--surface-2, var(--surface-1));
		color: var(--text);
		font: inherit;
		font-size: 12px;
		font-weight: 600;
		text-align: left;
	}
	.removals .section {
		border-top: none;
	}
	.section .count {
		color: var(--text-muted);
		font-weight: 400;
	}
	.fold {
		cursor: pointer;
	}
	.fold:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: -2px;
	}
	.chevron {
		display: inline-flex;
		transform: rotate(-90deg);
		transition: transform 0.12s;
	}
	.chevron.opened {
		transform: none;
	}
	.change {
		color: var(--accent-strong);
	}
	.field {
		display: grid;
		gap: 5px;
		font-size: 12px;
		color: var(--text-muted);
	}
	.field input {
		padding: 6px 8px;
		border: 1px solid var(--border);
		border-radius: 6px;
		background: var(--surface-1);
		color: var(--text);
		font-size: 13px;
	}
	.plan + .note {
		margin-top: 10px;
	}
	.note {
		margin: 0 0 8px;
		color: var(--warn);
		font-size: 12px;
	}
	.plan {
		display: grid;
		border: 1px solid var(--border);
		border-radius: 8px;
		max-height: 46dvh;
		overflow: auto;
	}
	.row {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr) 80px 110px;
		align-items: center;
		gap: 10px;
		padding: 7px 10px;
		border-top: 1px solid var(--border-subtle);
		font-size: 13px;
	}
	.row.head {
		position: sticky;
		top: 0;
		z-index: 1;
		border-top: none;
		background: var(--surface-2, var(--surface-1));
		color: var(--text-muted);
		font-size: 12px;
		font-weight: 600;
	}
	.row.off .what,
	.row.off .port {
		opacity: 0.6;
	}
	.row input[type='checkbox'],
	.check input {
		accent-color: var(--accent);
	}
	.what {
		display: grid;
		gap: 1px;
		min-width: 0;
	}
	.what > * {
		overflow-wrap: anywhere;
	}
	small {
		color: var(--text-muted);
		font-size: 12px;
	}
	.problem {
		color: var(--bad);
	}
	.warn {
		color: var(--warn);
	}
	.port {
		text-align: right;
	}
	.local input {
		width: 100%;
		padding: 4px 6px;
		border: 1px solid var(--border);
		border-radius: 6px;
		background: var(--surface-1);
		color: var(--text);
		font-size: 13px;
	}
	.local input.chosen {
		color: var(--text-muted);
	}
	@media (max-width: 560px) {
		.row {
			grid-template-columns: auto minmax(0, 1fr) 90px;
		}
		.row .port {
			display: none;
		}
	}
	.options {
		display: flex;
		flex-wrap: wrap;
		gap: 8px 18px;
		margin-top: 12px;
		font-size: 13px;
	}
	.check {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.error {
		margin: 12px 0 0;
		padding: 10px 12px;
		border-radius: 8px;
		background: color-mix(in srgb, var(--bad) 10%, transparent);
		color: var(--bad);
		overflow-wrap: anywhere;
	}
	.status {
		margin: 10px 0 0;
		color: var(--text-muted);
		font-size: 12px;
	}
	.buttons {
		display: flex;
		justify-content: flex-end;
		gap: 8px;
		margin-top: 16px;
	}
	.buttons .back {
		margin-right: auto;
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
