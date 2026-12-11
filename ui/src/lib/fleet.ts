import { plural, t } from './i18n';
import { coreText } from './i18n/errors';
import type { FleetCluster, Health, KindPulse } from './api';

/** How a context is doing on the fleet page, and the words for it. */
export interface FleetState {
	/** Null while it is being checked. */
	health: Health | null;
	/** `Unreachable`, `2 pods failing`, `Healthy`. */
	summary: string;
	/** The API server did not answer: a different problem from failing workloads. */
	unreachable?: boolean;
}

const WORKLOADS = ['Deployment', 'StatefulSet', 'DaemonSet'];

/**
 * The workloads of the three kinds, counted together. Its resource is the kind to open: the one
 * with failing workloads, else one with warnings, else Deployments.
 */
export function workloads(kinds: KindPulse[]): KindPulse | null {
	const found = kinds.filter((k) => WORKLOADS.includes(k.kind));
	if (!found.length) return null;
	const listed = found.filter((k) => !k.error);
	const troubled = listed.find((k) => k.failed > 0) ?? listed.find((k) => k.warning > 0) ?? found[0];
	return {
		kind: 'Workload',
		resource: troubled.resource,
		total: listed.reduce((n, k) => n + k.total, 0),
		ok: listed.reduce((n, k) => n + k.ok, 0),
		warning: listed.reduce((n, k) => n + k.warning, 0),
		failed: listed.reduce((n, k) => n + k.failed, 0),
		error: listed.length ? null : found[0].error
	};
}

/** Failing nodes count most, then failing workloads and pods; warnings only make it a warning. */
export function fleetState(cluster: FleetCluster | null): FleetState {
	if (!cluster) return { health: null, summary: t('Checking…') };
	if (!cluster.version) return { health: 'failed', summary: t('Unreachable'), unreachable: true };
	const nodes = cluster.kinds.find((k) => k.kind === 'Node');
	const pods = cluster.kinds.find((k) => k.kind === 'Pod');
	const work = workloads(cluster.kinds);
	const failed: string[] = [];
	const warned: string[] = [];
	if (nodes?.failed) failed.push(plural(nodes.failed, '{n} node not ready', '{n} nodes not ready'));
	if (work?.failed) failed.push(plural(work.failed, '{n} workload failing', '{n} workloads failing'));
	if (pods?.failed) failed.push(plural(pods.failed, '{n} pod failing', '{n} pods failing'));
	if (nodes?.warning) warned.push(plural(nodes.warning, '{n} node cordoned or under pressure', '{n} nodes cordoned or under pressure'));
	if (work?.warning) warned.push(plural(work.warning, '{n} workload not fully ready', '{n} workloads not fully ready'));
	if (pods?.warning) warned.push(plural(pods.warning, '{n} pod not ready', '{n} pods not ready'));
	// Warnings would only lengthen the line; the counts below show them.
	if (failed.length) return { health: 'failed', summary: failed.join(' · ') };
	if (warned.length) return { health: 'warning', summary: warned.join(' · ') };
	// Someone limited to some namespaces may seldom list the nodes, which belong to no namespace.
	return listedState(cluster, [cluster.namespaces?.length ? null : nodes, pods, work]);
}

/**
 * A cluster where nothing fails: healthy when everything could be counted. Counts that could
 * not be had may hide what fails, so then it needs a look.
 */
function listedState(cluster: FleetCluster, counted: (KindPulse | null | undefined)[]): FleetState {
	const partly = t('Reachable, but not everything could be listed');
	if (cluster.forbidden) return { health: 'warning', summary: t('Reachable, but pods may not be listed across the cluster') };
	if (cluster.error) return { health: 'warning', summary: partly };
	if (cluster.kinds.every((k) => k.error)) return { health: 'warning', summary: t('Reachable, nothing may be listed') };
	if (counted.some((k) => k?.error)) return { health: 'warning', summary: partly };
	return { health: 'ok', summary: t('Healthy') };
}

/** A connection error without the layers of the HTTP client it went through. */
export function connectError(message: string): string {
	return coreText(message.replace(/^ServiceError: /, '').replace(/client error \(Connect\): /, '').replace(/ \(os error \d+\)/g, ''));
}

/** The API server's host, without the scheme. */
export function serverHost(server: string | null): string {
	if (!server) return '';
	try {
		return new URL(server).host;
	} catch {
		return server;
	}
}

/** Runs `task` for each item, at most `limit` at once, in their order. */
export async function eachLimited<T>(items: T[], limit: number, task: (item: T) => Promise<void>) {
	let next = 0;
	const worker = async () => {
		while (next < items.length) await task(items[next++]);
	};
	await Promise.all(Array.from({ length: Math.min(limit, items.length) }, worker));
}
