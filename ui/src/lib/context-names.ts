import type { KubeconfigFile } from './api';
import { sourcesOf } from './fleet-view';
import { t } from './i18n';

/** Context names that say nothing about the cluster, so another one is offered even when free. */
const GENERIC = new Set(['default', 'kubernetes-admin@kubernetes']);

/** File names that say nothing about the cluster, as the core's in `clashes.rs`. */
const GENERIC_FILES = new Set(['config', 'kubeconfig', 'kube-config', 'kube_config', 'admin', 'default']);

/** A context of a kubeconfig about to be added, as far as its name goes. */
export interface Offered {
	name: string;
	server?: string | null;
	/** A context with this name is already there. */
	taken: boolean;
}

/** The name of a kubeconfig file without its extension, or '' when it says nothing. */
export function fileStem(source: string): string {
	// A second download of the same file is `kubeconfig (1).yaml`.
	const stem = source
		.replace(/\.(ya?ml|json|conf|kubeconfig)$/i, '')
		.replace(/ \(\d+\)$/, '')
		.trim();
	return GENERIC_FILES.has(stem.toLowerCase()) ? '' : stem;
}

/** The host of a server address, such as `nas.local` for `https://nas.local:6443`. */
export function serverHost(server: string | null | undefined): string {
	if (!server) return '';
	try {
		// As the core names it: `fd00::1`, not `[fd00::1]`.
		return new URL(server).hostname.replace(/^\[(.*)\]$/, '$1');
	} catch {
		return '';
	}
}

/** `base`, or `base-2`, `base-3` and so on, whichever is not in `used`. */
function free(base: string, used: Set<string>): string {
	let name = base;
	for (let n = 2; used.has(name); n++) name = `${base}-${n}`;
	return name;
}

/**
 * The name each context is offered under: its own, unless that is taken or says nothing, then
 * one from the file's name or the server's host. No two get the same name.
 */
export function suggestNames(contexts: Offered[], source: string, existing: Iterable<string>): Record<string, string> {
	const used = new Set(existing);
	for (const c of contexts) if (c.taken) used.add(c.name);
	const names: Record<string, string> = {};
	const keep = contexts.filter((c) => !used.has(c.name) && !GENERIC.has(c.name));
	for (const c of keep) {
		names[c.name] = c.name;
		used.add(c.name);
	}
	const stem = fileStem(source);
	for (const c of contexts) {
		if (names[c.name]) continue;
		const fromFile = stem && contexts.length > 1 ? `${stem}-${c.name}` : stem;
		const name = free(fromFile || serverHost(c.server) || c.name, used);
		names[c.name] = name;
		used.add(name);
	}
	return names;
}

/**
 * Why each chosen context cannot be added under its name in `names`, by its name in the file;
 * a context that can is left out. `existing` holds the names already there.
 */
export function nameProblems(chosen: string[], names: Record<string, string>, existing: Set<string>): Record<string, string> {
	const final = (name: string) => (names[name] ?? name).trim();
	const problems: Record<string, string> = {};
	for (const name of chosen) {
		const to = final(name);
		if (!to) problems[name] = t('Give it a name.');
		else if (existing.has(to)) problems[name] = t('A context with this name is already there.');
		else if (chosen.some((other) => other !== name && final(other) === to)) problems[name] = t('Another context here gets this name too.');
	}
	return problems;
}

/** A context that has the same name in its file as a context in another file. */
export interface ClashingContext {
	/** Its name in Kubri. */
	name: string;
	/** The file it comes from, or null when it is not one of the files listed. */
	path: string | null;
}

/**
 * The contexts that have the same name in their files, by that name: first the one that kept
 * it, then those Kubri named after their files. Each can be given a display name of its own.
 */
export function clashGroups(files: KubeconfigFile[]): { name: string; contexts: ClashingContext[] }[] {
	const sources = sourcesOf(files);
	const groups = new Map<string, ClashingContext[]>();
	for (const file of files) {
		for (const [from, to] of Object.entries(file.renamed)) {
			const group = groups.get(from) ?? [{ name: from, path: sources[from] ?? null }];
			group.push({ name: to, path: file.path });
			groups.set(from, group);
		}
	}
	return [...groups].map(([name, contexts]) => ({ name, contexts }));
}
