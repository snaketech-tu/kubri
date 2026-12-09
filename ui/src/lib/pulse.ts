import type { Attention, KindPulse, ObjectRef, RecentEvent, Utilization } from './api';
import { attentionTitle } from './causes';
import { t } from './i18n';

const KIND_LABELS: Record<string, string> = {
	HorizontalPodAutoscaler: t('Autoscalers'),
	PersistentVolumeClaim: t('Volume claims'),
	PersistentVolume: t('Volumes')
};

/** The plural name a pulse tile shows. */
export function kindLabel(pulse: KindPulse) {
	return KIND_LABELS[pulse.kind] ?? `${pulse.kind}s`;
}

/** How full a resource is, from 0 to 1: measured use, or requests without metrics-server. */
export function fill(u: Utilization): { value: number; measured: boolean } | null {
	if (!u.capacity) return null;
	if (u.used !== null) return { value: u.used / u.capacity, measured: true };
	if (u.requested !== null) return { value: u.requested / u.capacity, measured: false };
	return null;
}

/** How much room is left: what running pods reserve, what they use, and what waits for a node. */
export interface Room {
	capacity: number;
	/** Requested by pods a node has taken, in all namespaces; null without access to pods. */
	reserved: number | null;
	/** What is not reserved: room for new pods. Null when not every pod could be counted. */
	free: number | null;
	used: number | null;
	/** Requested by pods no node has taken yet. */
	waiting: number;
	/** The waiting pods ask for more than is left: they cannot start until room is made. */
	short: boolean;
	/** The selected namespace's part of `reserved` and `used`. */
	namespace: { reserved: number; used: number | null } | null;
	/** Only the selected namespace could be counted. */
	partial: boolean;
	/** The main number, from 0: reserved, or used when requests are not known. */
	value: number;
}

/** The answer to "is there room for more pods?" for one resource. */
export function room(u: Utilization): Room | null {
	if (!u.capacity) return null;
	const waiting = u.waiting ?? 0;
	const reserved = u.requested === null ? null : Math.max(0, u.requested - waiting);
	const main = reserved ?? u.used;
	if (main === null) return null;
	const partial = !!u.partial;
	const short = reserved !== null && !partial && waiting > 0 && waiting > u.capacity - reserved;
	return {
		capacity: u.capacity,
		reserved,
		free: reserved === null || partial ? null : Math.max(0, u.capacity - reserved),
		used: u.used,
		waiting,
		short,
		namespace: partial ? null : (u.namespace ?? null),
		partial,
		value: main / u.capacity
	};
}

/** The selected namespace's part as a whole Utilization, for its trend line. */
export function namespacePart(u: Utilization): Utilization {
	if (!u.namespace) return u;
	return { ...u, used: u.namespace.used, requested: u.namespace.reserved, waiting: null, namespace: null };
}

/** What the trend line records: use, or requests without metrics-server, of the namespace when one is selected. */
export function trendValue(u: Utilization): number | null {
	const part = namespacePart(u);
	return part.used ?? part.requested;
}

/** Meter severity: the fill turns amber, then red, as the cluster fills up. */
export function meterTone(value: number): 'accent' | 'warn' | 'bad' {
	return value >= 0.9 ? 'bad' : value >= 0.75 ? 'warn' : 'accent';
}

export interface Sample {
	/** Milliseconds since the epoch. */
	at: number;
	value: number;
}

/** How far back the trend lines go. */
export const HISTORY_MS = 10 * 60 * 1000;

/** Adds a sample and drops the ones that fell out of the window. */
export function record(history: Sample[], value: number | null, at: number): Sample[] {
	const kept = history.filter((s) => s.at > at - HISTORY_MS);
	return value === null ? kept : [...kept, { at, value }];
}

/** One workload, or one object of no workload, that needs a look. */
export interface AttentionItem {
	/** Stays the same between refreshes. */
	key: string;
	/** What the item is about, such as the Deployment its failing pods belong to. */
	kind: string;
	name: string;
	namespace: string | null;
	/** A plain headline, such as "web keeps restarting". */
	title: string;
	/** One line under it: the kubelet's words, or the state of what fails. */
	message: string;
	/** The original words, for the tooltip. */
	detail: string;
	/** What Investigate opens: the worst object in it, what the latest warning is about, or itself. */
	target: ObjectRef;
	/** The latest warning about it, if there was one in the last hour. */
	event: RecentEvent | null;
	/** Its pods that are not healthy, when they are what fails. */
	pods: ObjectRef[];
	/** How many of its pods are not healthy; `pods` names the first few. */
	affected: number;
	/** How often the warnings came, together. */
	count: number;
	severity: 'critical' | 'warning';
	/** The pod and container whose last run's log may say why it stopped. */
	log: { pod: ObjectRef; container: string } | null;
}

/**
 * Reasons that mean something is down or cannot start. Others, such as FailedScheduling or
 * Unhealthy, may resolve on their own and stay warnings.
 */
const CRITICAL = /BackOff|CrashLoop|OOM|Evicted|ImagePull|ErrImage|Error|^Failed(Create|Mount|AttachVolume)?$/;

/** States of objects, as the core words them, in plain words. `Init:` is left off before. */
const STATES: [RegExp, (name: string) => string][] = [
	[/^OOMKilled/, (n) => t('{name} ran out of memory', { name: n })],
	[/^CrashLoopBackOff/, (n) => t('{name} keeps restarting', { name: n })],
	[/ImagePull|ErrImage|InvalidImageName/, (n) => t('{name} cannot pull its image', { name: n })],
	[/^(CreateContainerConfigError|CreateContainerError|RunContainerError|PreStartHookError|PostStartHookError|Error \(exit)/, (n) => t('{name} has a container that fails', { name: n })],
	[/^Unschedulable$/, (n) => t('{name} cannot be placed on a node', { name: n })],
	[/^Evicted$/, (n) => t('{name} was evicted from its node', { name: n })],
	[/^NotReady$/, (n) => t('{name} is not ready', { name: n })],
	[/Pressure/, (n) => t('{name} is short of resources', { name: n })],
	[/rollout stuck/, (n) => t('{name} is stuck in its rollout', { name: n })],
	[/^0\/\d+ ready$/, (n) => t('{name} has no ready pods', { name: n })],
	[/^\d+\/\d+ ready$/, (n) => t('{name} has pods that are not ready', { name: n })],
	[/^Running · \d+\/\d+ ready$/, (n) => t('{name} fails its health checks', { name: n })],
	[/^(BackoffLimitExceeded|DeadlineExceeded|Failed)$/, (n) => t('{name} failed', { name: n })],
	[/^Lost/, (n) => t('{name} lost its volume', { name: n })],
	[/^(Pending|ContainerCreating|PodInitializing)/, (n) => t('{name} does not start', { name: n })]
];

/** A headline for what the state of an object or its parts says, or null when it says nothing known. */
export function stateTitle(kind: string, name: string, states: string[]): string | null {
	if (kind === 'PersistentVolumeClaim' && states.some((s) => s.startsWith('Pending'))) {
		return t('{name} waits for a volume', { name });
	}
	for (const state of states.map((s) => s.replace(/^Init:/, ''))) {
		const found = STATES.find(([pattern]) => pattern.test(state));
		if (found) return found[1](name);
	}
	return null;
}

/** The headline: what fails, in plain words, or what the warnings say. */
function titleOf(entry: Attention): string {
	const name = entry.object.name;
	const message = entry.event?.message ?? '';
	// The warnings name a missing Secret or ConfigMap, which the state does not.
	if (entry.event && /\b(secret|configmap) "[^"]+" not found/i.test(message)) return attentionTitle(name, entry.reasons, message);
	const states = [...entry.objects.map((o) => o.detail), entry.state].filter(Boolean);
	const known = stateTitle(entry.kind, name, states);
	if (known) return known;
	if (entry.event) return attentionTitle(name, entry.reasons, message);
	return `${name}: ${states[0] ?? ''}`;
}

/** The state of an entry in one line: its own, then what its parts say, each once. */
function stateLine(entry: Attention): string {
	return [...new Set([entry.state, ...entry.objects.map((o) => o.detail)].filter(Boolean))].join(' · ');
}

function severityOf(entry: Attention): AttentionItem['severity'] {
	if (entry.health) return entry.health === 'failed' ? 'critical' : 'warning';
	return entry.reasons.some((r) => CRITICAL.test(r)) ? 'critical' : 'warning';
}

function logOf(entry: Attention): AttentionItem['log'] {
	const crashing = entry.objects.find((o) => o.container);
	if (crashing?.container) return { pod: crashing.object, container: crashing.container };
	const container = entry.event ? restartingContainer(entry.event.message) : null;
	if (entry.event && container && entry.event.objectKind === 'Pod') return { pod: entry.event.object, container };
	return null;
}

/** What needs a look, as the overview lists it: what fails first, then what the warnings say. */
export function attentionItems(entries: Attention[]): AttentionItem[] {
	const items = entries.map((entry): AttentionItem => {
		const pods = entry.objects.filter((o) => o.kind === 'Pod').map((o) => o.object);
		const line = stateLine(entry);
		const event = entry.event;
		return {
			key: `${entry.kind}/${entry.object.namespace ?? ''}/${entry.object.name}`,
			kind: entry.kind,
			name: entry.object.name,
			namespace: entry.object.namespace ?? null,
			title: titleOf(entry),
			// The kubelet's words name the image or container; the state stays in the tooltip.
			message: event ? shortMessage(event.reason, event.message) : line,
			detail: [line, event && `${entry.reasons.join(', ')}: ${event.message}`].filter(Boolean).join('\n'),
			target: entry.objects.at(0)?.object ?? event?.object ?? entry.object,
			event,
			pods,
			affected: pods.length === entry.objects.length ? entry.unhealthy : pods.length,
			count: entry.warnings,
			severity: severityOf(entry),
			log: logOf(entry)
		};
	});
	const rank = (item: AttentionItem) => (item.severity === 'critical' ? 0 : 1);
	return items.sort((a, b) => rank(a) - rank(b));
}

/** Whether a kind has objects that need a look, so its list opens on those. */
export function troubled(kind: KindPulse | null | undefined): boolean {
	return !!kind && !kind.error && kind.failed + kind.warning > 0;
}

/** Whether a resource is full enough that what uses it most is worth a look. */
export function crowded(u: Utilization): boolean {
	const r = room(u);
	return !!r && (r.short || meterTone(r.value) !== 'accent');
}

/** The container a "Back-off restarting failed container" warning names. */
export function restartingContainer(message: string): string | null {
	return /^Back-off restarting failed container\s+"?([^\s"]+)"?/i.exec(message)?.[1] ?? null;
}

/**
 * A kubelet text in plain words. The original stays in the tooltip. Unknown texts are cut at
 * the first sentence and at 140 characters. How often it came is shown beside it: that counts
 * the warnings, not restarts or pulls, and since the event began rather than in the last hour.
 */
export function shortMessage(reason: string, message: string): string {
	const back = restartingContainer(message);
	if (back) return t('Container {name} keeps restarting', { name: back });
	const pull = /(?:Failed to pull image|Error: ErrImagePull|ImagePullBackOff).*?"([^"]+)"/i.exec(message);
	if (pull) return t('Cannot pull image {image}', { image: pull[1] });
	if (/^Back-off pulling image\s+"([^"]+)"/i.test(message)) {
		return t('Cannot pull image {image}', { image: /"([^"]+)"/.exec(message)?.[1] ?? '' });
	}
	if (/OOMKilled/i.test(message) || reason === 'OOMKilling') return t('Ran out of memory and was stopped');
	const nodes = /^(0\/\d+ nodes are available)/.exec(message);
	if (nodes) return t('Cannot be scheduled: {nodes}', { nodes: nodes[1] });
	const first = message.split(/(?<=\.)\s/)[0].replace(/\.$/, '');
	return first.length > 140 ? `${first.slice(0, 137)}…` : first;
}

/**
 * Kinds the cards above Resource health already count (pods, nodes), and ReplicaSets, which only
 * repeat their Deployments: listing them again would count one problem twice.
 */
const COUNTED_ABOVE = ['Pod', 'Node', 'ReplicaSet'];

/** Kinds with problems first (keeping their order), then the healthy ones. */
export function splitKinds(all: KindPulse[]): { problems: KindPulse[]; healthy: KindPulse[] } {
	const kinds = all.filter((k) => !COUNTED_ABOVE.includes(k.kind));
	const sick = (k: KindPulse) => Boolean(k.error) || k.failed > 0 || k.warning > 0;
	return { problems: kinds.filter(sick), healthy: kinds.filter((k) => !sick(k)) };
}

/** How many polls a list row's trend keeps. */
export const TRAIL_LENGTH = 20;

/** Adds a reading to a row's trend and keeps the latest ones. */
export function pushTrail(trail: number[] | undefined, value: number): number[] {
	return [...(trail ?? []), value].slice(-TRAIL_LENGTH);
}
