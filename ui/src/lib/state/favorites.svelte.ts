import { backend, type FavoriteCopy, type FavoriteForward, type FavoriteStart, type KubeObject, type PortForwardInfo } from '../api';
import { errorMessage } from '../format';
import { plural, t } from '../i18n';
import { coreText } from '../i18n/errors';
import type { AppState } from '../state.svelte';
import { fewAtATime, forwardKind, isSuggestionKept, refOfKind, suggestedEntries, type ForwardEntry, type ForwardKind } from '../forward-import';
import { startedText } from '../forwards';
import { PORT_FORWARDS_KEY } from '../pods';
import { sameResource } from './model';

/** Whether a running forward is a favorite. */
export function isForwardOf(favorite: FavoriteForward, forward: PortForwardInfo) {
	return (
		sameResource(favorite.target.resource, forward.target.resource) &&
		(favorite.target.namespace ?? null) === (forward.target.namespace ?? null) &&
		favorite.target.name === forward.target.name &&
		favorite.remotePort === forward.remotePort &&
		favorite.localPort === forward.localPort
	);
}

/** What a favorite forwards, from the target to the local port. */
export function favoriteRoute(f: FavoriteForward) {
	return t('{target} on port {port}', { target: `${f.target.resource.plural}/${f.target.name}:${f.remotePort}`, port: f.localPort });
}

/** A favorite's name, or what it forwards when it has none. */
export function favoriteLabel(f: FavoriteForward) {
	return f.name?.trim() || favoriteRoute(f);
}

/** Tells the favorites of a context apart, whatever they are named. */
export function favoriteKey(f: FavoriteForward) {
	return `${f.target.resource.group}/${f.target.resource.plural}/${f.target.namespace ?? ''}/${f.target.name}:${f.remotePort}:${f.localPort}`;
}

/** Whether a favorite listens elsewhere now than it did: on another local port or address. */
export function movedTo(before: FavoriteForward, after: FavoriteForward) {
	return favoriteKey(before) !== favoriteKey(after) || (before.address || '') !== (after.address || '');
}

/**
 * Why `edited` cannot take the place of `old` among the favorites `kept`: another favorite
 * forwards the same, or listens on the same local port. Null when it can.
 */
export function editProblem(kept: FavoriteForward[], old: FavoriteForward, edited: FavoriteForward): 'same' | 'port' | null {
	const others = kept.filter((f) => f !== old && favoriteKey(f) !== favoriteKey(old));
	if (others.some((f) => favoriteKey(f) === favoriteKey(edited))) return 'same';
	if (others.some((f) => f.localPort === edited.localPort)) return 'port';
	return null;
}

/**
 * The favorite `current` with what was changed from `old` to `edited`, so a change saved
 * meanwhile, such as a rename, stays unless the same field was changed too.
 */
export function mergeEdit(old: FavoriteForward, current: FavoriteForward, edited: FavoriteForward): FavoriteForward {
	const merged: Record<string, unknown> = { ...current };
	for (const [key, value] of Object.entries(edited)) {
		if (!same(value, old[key as keyof FavoriteForward])) merged[key] = value;
	}
	return merged as FavoriteForward;
}

/** Whether two values hold the same, whatever the order of their fields. */
export function same(a: unknown, b: unknown): boolean {
	const plain = (v: unknown): unknown =>
		v && typeof v === 'object' && !Array.isArray(v)
			? Object.fromEntries(
					Object.entries(v)
						.filter(([, x]) => x !== undefined)
						.sort(([x], [y]) => x.localeCompare(y))
						.map(([k, x]) => [k, plain(x)])
				)
			: v;
	return JSON.stringify(plain(a)) === JSON.stringify(plain(b));
}

/** The messages to show for failures: one each for the first few, and the rest counted. */
export function fewFailures(messages: string[]): string[] {
	return messages.length > 3 ? [...messages.slice(0, 3), t('{n} more did not work', { n: messages.length - 3 })] : messages;
}

/** Favorites by namespace, in the order of their first favorite, for groups in lists. */
export function byNamespace(favorites: FavoriteForward[]): { namespace: string; favorites: FavoriteForward[] }[] {
	const groups = new Map<string, FavoriteForward[]>();
	for (const f of favorites) {
		const ns = f.target.namespace ?? '';
		groups.set(ns, [...(groups.get(ns) ?? []), f]);
	}
	return [...groups].map(([namespace, favorites]) => ({ namespace, favorites }));
}

/** The workloads whose pod template can carry the k9s port-forwards annotation. */
const ANNOTATED_KINDS: ForwardKind[] = ['deployments', 'statefulsets', 'daemonsets'];

/** The port-forwards kept per context, to start with one click or whenever Kubri connects. */
export class FavoriteForwards {
	/** Favorites being started or stopped, so a second click waits for the first. */
	switching = $state.raw<FavoriteForward[]>([]);
	/** Forwards the workloads of each context ask for in their k9s annotation, looked for once per context. */
	suggested = $state.raw<Record<string, ForwardEntry[]>>({});
	/** The contexts looked at for suggestions already, or being looked at. */
	#looked: string[] = [];
	#app: AppState;

	constructor(app: AppState) {
		this.#app = app;
	}

	/** Starts the connected context's favorites that start on connect, as after connecting. */
	async startAll() {
		let results: FavoriteStart[];
		try {
			results = await backend.call('startFavoriteForwards');
		} catch {
			return;
		}
		if (!results.length) return;
		void this.#app.refreshForwards();
		const failed = results.filter((r) => r.error);
		const started = results.length - failed.length;
		if (started) this.#app.toast(plural(started, 'Started {n} favorite port-forward', 'Started {n} favorite port-forwards'));
		this.#failures(failed.map(({ favorite, error }) => t('{name} did not start: {error}', { name: favoriteLabel(favorite), error: coreText(error ?? '') })));
	}

	#failures(messages: string[]) {
		for (const message of fewFailures(messages)) this.#app.toast(message, 'bad');
	}

	/** The favorite a running forward is, if it is one. */
	of(forward: PortForwardInfo): FavoriteForward | undefined {
		return this.#app.prefs.contextSettingsOf(forward.context).forwards?.find((f) => isForwardOf(f, forward));
	}

	/** The connected context's favorite port-forwards. */
	get here(): FavoriteForward[] {
		const cluster = this.#app.cluster;
		return cluster ? (this.#app.prefs.contextSettingsOf(cluster.context).forwards ?? []) : [];
	}

	/** The running forward of a favorite of the connected context, if it runs. */
	running(favorite: FavoriteForward): PortForwardInfo | undefined {
		return this.#app.forwards.find((f) => f.context === this.#app.cluster?.context && isForwardOf(favorite, f));
	}

	/** Starts a favorite of the connected context, or stops it if it runs. */
	async switch(favorite: FavoriteForward) {
		const app = this.#app;
		const context = app.cluster?.context;
		if (!context || this.switching.includes(favorite)) return;
		this.switching = [...this.switching, favorite];
		let running: PortForwardInfo | undefined;
		try {
			await app.refreshForwards();
			running = this.running(favorite);
			if (running) {
				await backend.call('stopPortForward', { id: running.id });
				app.toast(t('Stopped {name}', { name: favoriteLabel(favorite) }));
			} else {
				const f = await backend.call('startPortForward', {
					target: { ...favorite.target, context },
					remotePort: favorite.remotePort,
					localPort: favorite.localPort,
					address: favorite.address || null
				});
				app.toast(startedText(f));
			}
		} catch (err) {
			app.toast(running ? errorMessage(err) : t('{name} did not start: {error}', { name: favoriteLabel(favorite), error: errorMessage(err) }), 'bad');
		} finally {
			this.switching = this.switching.filter((f) => f !== favorite);
			await app.refreshForwards();
		}
	}

	/** Whether a favorite of the connected context starts whenever Kubri connects. */
	async setStartOnConnect(favorite: FavoriteForward, startOnConnect: boolean) {
		await this.#change(favorite, { startOnConnect });
	}

	/** Names a favorite of the connected context; an empty name shows its target again. */
	async rename(favorite: FavoriteForward, name: string) {
		name = name.trim();
		if (name === (favorite.name ?? '')) return true;
		return this.#change(favorite, { name });
	}

	/**
	 * Puts `edited` in the place of a favorite of the connected context, `old` as the dialog
	 * found it; what changed since then stays unless edited too. A favorite that runs
	 * starts again with the new target, ports or address. Says why when it cannot be saved,
	 * with an empty text when a message said it already.
	 */
	async edit(old: FavoriteForward, edited: FavoriteForward): Promise<string | null> {
		const app = this.#app;
		const context = app.cluster?.context;
		if (!context) return t('not connected to a cluster, select a context first');
		const settings = app.prefs.contextSettingsOf(context);
		const kept = settings.forwards ?? [];
		// Settings read again since the dialog opened hold equal favorites, not the same ones.
		const at = kept.indexOf(old) !== -1 ? kept.indexOf(old) : kept.findIndex((f) => favoriteKey(f) === favoriteKey(old));
		if (at === -1) return t('This favorite is no longer kept. Close this dialog and look again.');
		const current = kept[at];
		edited = mergeEdit(old, current, edited);
		if (same(edited, current)) return null;
		const problem = editProblem(kept, current, edited);
		if (problem === 'same') return t('Another favorite forwards the same already.');
		if (problem === 'port') return t('Another favorite uses local port {port}. Choose another.', { port: edited.localPort });
		await app.refreshForwards();
		const running = this.running(current);
		const forwards = kept.map((f, i) => (i === at ? edited : f));
		if (!(await app.prefs.setContextSettings(context, { ...settings, forwards }))) return ''; // The settings said why.
		if (!running || !movedTo(current, edited)) {
			app.toast(t('Saved {name}', { name: favoriteLabel(edited) }));
			return null;
		}
		// It ran as it was; it runs on as it is now. The saved settings hold their own copy of it.
		const saved = this.here.find((f) => favoriteKey(f) === favoriteKey(edited)) ?? edited;
		this.switching = [...this.switching, saved];
		try {
			await backend.call('stopPortForward', { id: running.id });
			const f = await backend.call('startPortForward', {
				target: { ...edited.target, context },
				remotePort: edited.remotePort,
				localPort: edited.localPort,
				address: edited.address || null
			});
			const values = { name: favoriteLabel(edited), local: `${f.address}:${f.localPort}`, pod: `${f.pod}:${f.podPort}` };
			app.toast(f.waiting ? t('Saved {name}, now forwarding {local} once a pod is ready', values) : t('Saved {name}, now forwarding {local} to {pod}', values));
		} catch (err) {
			app.toast(t('Saved {name}, but it did not start again: {error}', { name: favoriteLabel(edited), error: errorMessage(err) }), 'bad');
		} finally {
			this.switching = this.switching.filter((f) => f !== saved);
			await app.refreshForwards();
		}
		return null;
	}

	/** Puts a favorite of the connected context in a stack, empty for none, and names its variables. */
	async setDetails(favorite: FavoriteForward, details: { group: string; env: string }) {
		const group = details.group.trim() || undefined;
		const env = details.env.trim() || undefined;
		if ((group ?? '') === (favorite.group ?? '') && (env ?? '') === (favorite.env ?? '')) return true;
		return this.#change(favorite, { group, env });
	}

	/** Renames a stack of the connected context; an empty name takes its favorites out of it. */
	async renameStack(stack: string, name: string) {
		name = name.trim();
		if (name === stack) return true;
		return this.#changeAll((f) => f.group === stack, { group: name || undefined });
	}

	/** Whether favorites of the connected context start whenever Kubri connects, all at once. */
	async setStartOnConnectAll(favorites: FavoriteForward[], startOnConnect: boolean) {
		return this.#changeAll((f) => favorites.includes(f), { startOnConnect });
	}

	/**
	 * Starts the favorites an import moved to another local port or address again where they are
	 * now, if they ran: the forward on the old port is no longer theirs. All stop first, so
	 * favorites that swap ports find theirs free.
	 */
	async startMovedAgain(changes: [FavoriteForward, FavoriteForward][]) {
		await this.#app.refreshForwards();
		const moved = changes.filter(([old, now]) => movedTo(old, now) && !!this.running(old));
		for (const [old] of moved) {
			const running = this.running(old);
			if (!running) continue;
			try {
				await backend.call('stopPortForward', { id: running.id });
			} catch (err) {
				this.#app.toast(errorMessage(err), 'bad');
			}
		}
		const here = this.here;
		const now = moved.map(([, f]) => here.find((h) => favoriteKey(h) === favoriteKey(f)) ?? f);
		if (now.length) await this.switchAll(now, true);
	}

	/** Replaces the favorites of the connected context, as an import applied in full does. */
	async replace(forwards: FavoriteForward[]) {
		const context = this.#app.cluster?.context;
		if (!context) return false;
		return this.#app.prefs.setContextSettings(context, { ...this.#app.prefs.contextSettingsOf(context), forwards });
	}

	/** Copies favorites to another context on the same local ports; null when it failed, with a toast. */
	async copyTo(context: string, favorites: FavoriteForward[]): Promise<FavoriteCopy | null> {
		try {
			const copy = await backend.call('copyFavoriteForwards', { to: context, favorites });
			this.#app.prefs.settings = copy.settings;
			return copy;
		} catch (err) {
			this.#app.toast(errorMessage(err), 'bad');
			return null;
		}
	}

	/** Suggested forwards of the connected context that are no favorites yet. */
	get suggestions(): ForwardEntry[] {
		const context = this.#app.cluster?.context;
		const here = this.here;
		return (context ? (this.suggested[context] ?? []) : []).filter((e) => !isSuggestionKept(e, here));
	}

	/** Leaves the connected context's suggestions out until Kubri starts again. */
	dismissSuggestions() {
		const context = this.#app.cluster?.context;
		if (context) this.suggested = { ...this.suggested, [context]: [] };
	}

	/**
	 * Looks once per context for workloads whose pods ask for port-forwards in their k9s
	 * annotation, in the namespaces this context shows: one search, then each such workload.
	 */
	async discover() {
		const app = this.#app;
		const context = app.cluster?.context;
		if (!context || app.cluster?.snapshot || this.#looked.includes(context)) return;
		const kinds = ANNOTATED_KINDS.flatMap((kind) => {
			const resource = refOfKind(app.resources, kind);
			return resource ? [resource] : [];
		});
		if (!kinds.length) return;
		this.#looked.push(context);
		try {
			const path = `spec.template.metadata.annotations['${PORT_FORWARDS_KEY}']`;
			const found = await backend.call('search', {
				text: '',
				kinds,
				allKinds: false,
				namespace: null,
				labels: '',
				fields: [{ path, op: '~', value: '.' }],
				// Named, so the search stays in this context if another is connected meanwhile.
				contexts: [context],
				limit: 200
			});
			const objects: { kind: ForwardKind; object: KubeObject }[] = [];
			await fewAtATime(found.hits, async ({ object: target }) => {
				const kind = forwardKind(target.resource.plural);
				if (!kind) return;
				try {
					objects.push({ kind, object: await backend.call('getObject', { target: { ...target, context } }) });
				} catch {
					// One that went away or cannot be read is no suggestion.
				}
			});
			this.suggested = { ...this.suggested, [context]: suggestedEntries(objects) };
		} catch {
			// Suggestions are a help; without them, favorites are added as always. Looked for again next time.
			this.#looked = this.#looked.filter((c) => c !== context);
		}
	}

	async #changeAll(which: (f: FavoriteForward) => boolean, change: Partial<FavoriteForward>) {
		const context = this.#app.cluster?.context;
		if (!context) return false;
		const settings = this.#app.prefs.contextSettingsOf(context);
		const forwards = (settings.forwards ?? []).map((f) => (which(f) ? { ...f, ...change } : f));
		return this.#app.prefs.setContextSettings(context, { ...settings, forwards });
	}

	#change(favorite: FavoriteForward, change: Partial<FavoriteForward>) {
		return this.#changeAll((f) => f === favorite, change);
	}

	/** Keeps a running forward as a favorite of its context, under `name` if given, or forgets it. */
	async toggle(forward: PortForwardInfo, name = '') {
		const settings = this.#app.prefs.contextSettingsOf(forward.context);
		const kept = settings.forwards ?? [];
		const known = this.of(forward);
		const { context: _, ...target } = forward.target;
		const forwards = known
			? kept.filter((f) => f !== known)
			: [
					...kept,
					{
						target,
						name: name.trim(),
						remotePort: forward.remotePort,
						localPort: forward.localPort,
						address: forward.address === '127.0.0.1' ? '' : forward.address,
						startOnConnect: false
					}
				];
		if (await this.#app.prefs.setContextSettings(forward.context, { ...settings, forwards })) {
			this.#app.toast(
				known
					? t('{name} is no longer a favorite', { name: favoriteLabel(known) })
					: t('{name} is a favorite: start it with one click under Port-forwards in the sidebar', { name: favoriteLabel(forwards.at(-1)!) })
			);
		}
	}

	/** Forgets a favorite of the connected context. */
	async remove(favorite: FavoriteForward) {
		const context = this.#app.cluster?.context;
		if (!context) return;
		const settings = this.#app.prefs.contextSettingsOf(context);
		await this.#app.prefs.setContextSettings(context, { ...settings, forwards: (settings.forwards ?? []).filter((f) => f !== favorite) });
	}

	/** Keeps more favorites for the connected context, after those it has. */
	async add(added: FavoriteForward[]) {
		const context = this.#app.cluster?.context;
		if (!context || !added.length) return false;
		const settings = this.#app.prefs.contextSettingsOf(context);
		return this.#app.prefs.setContextSettings(context, { ...settings, forwards: [...(settings.forwards ?? []), ...added] });
	}

	/**
	 * Starts the favorites of the connected context that do not run, or with `on` false stops
	 * those that do, and says in one message how many; each that failed has its own.
	 */
	async switchAll(favorites: FavoriteForward[], on: boolean) {
		const app = this.#app;
		const context = app.cluster?.context;
		if (!context) return;
		await app.refreshForwards();
		const todo = favorites.filter((f) => !!this.running(f) !== on && !this.switching.includes(f));
		if (!todo.length) return;
		this.switching = [...this.switching, ...todo];
		let done = 0;
		const failed: string[] = [];
		await fewAtATime(todo, async (favorite) => {
			try {
				const running = this.running(favorite);
				if (on) {
					await backend.call('startPortForward', {
						target: { ...favorite.target, context },
						remotePort: favorite.remotePort,
						localPort: favorite.localPort,
						address: favorite.address || null
					});
				} else if (running) {
					await backend.call('stopPortForward', { id: running.id });
				}
				done++;
			} catch (err) {
				failed.push(
					on ? t('{name} did not start: {error}', { name: favoriteLabel(favorite), error: errorMessage(err) }) : errorMessage(err)
				);
			} finally {
				this.switching = this.switching.filter((f) => f !== favorite);
			}
		});
		await app.refreshForwards();
		if (done) {
			app.toast(
				on
					? plural(done, 'Started {n} favorite port-forward', 'Started {n} favorite port-forwards')
					: plural(done, 'Stopped {n} favorite port-forward', 'Stopped {n} favorite port-forwards')
			);
		}
		this.#failures(failed);
	}
}
