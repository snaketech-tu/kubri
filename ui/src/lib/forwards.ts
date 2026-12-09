import type { ObjectRef, PortForwardInfo, ResourceInfo, SearchHit } from './api';
import type { SelectOption } from './select';
import { bytes, relative } from './format';
import { plural, t } from './i18n';

/** Whether a forward goes to a pod itself, which it cannot leave for another. */
export function toPod(forward: Pick<PortForwardInfo, 'target'>): boolean {
	return !forward.target.resource.group && forward.target.resource.plural === 'pods';
}

/** What to say when a forward started: the pod it goes to, or that it waits for one. */
export function startedText(forward: Pick<PortForwardInfo, 'address' | 'localPort' | 'pod' | 'podPort' | 'waiting'>): string {
	const local = `${forward.address}:${forward.localPort}`;
	return forward.waiting ? t('Forwarding {local} once a pod is ready', { local }) : t('Forwarding {local} to {pod}', { local, pod: `${forward.pod}:${forward.podPort}` });
}

/** What to say after picking a forward's pod again. */
export function reconnectedText(forward: Pick<PortForwardInfo, 'pod' | 'podReady' | 'waiting'>): string {
	if (forward.waiting) return t('No pod is ready yet. The forward waits for one.');
	return forward.podReady ? t('Now forwarding to {pod}', { pod: forward.pod }) : t('No pod is ready. The forward stays on {pod}.', { pod: forward.pod });
}

/** Where the forward came from when it last moved to another pod, for its row; null when it never moved or waits for a pod. */
export function movedFrom(forward: Pick<PortForwardInfo, 'moved' | 'waiting'>, now: number): string | null {
	const moved = forward.moved;
	return moved && !forward.waiting ? t('Moved here from {pod}, {when}', { pod: moved.from, when: relative(moved.at, now) }) : null;
}

/** Bytes sent to the pod and received from it, in short for the row. */
export function trafficShort(forward: Pick<PortForwardInfo, 'bytesSent' | 'bytesReceived'>): string {
	return `↑ ${bytes(forward.bytesSent)} ↓ ${bytes(forward.bytesReceived)}`;
}

/** The same in words, with the connections since the start. */
export function trafficText(forward: Pick<PortForwardInfo, 'totalConnections' | 'bytesSent' | 'bytesReceived'>): string {
	return plural(forward.totalConnections, '{n} connection since the start: {sent} sent to the pod, {received} received', '{n} connections since the start: {sent} sent to the pod, {received} received', {
		sent: bytes(forward.bytesSent),
		received: bytes(forward.bytesReceived)
	});
}

/** How the last connection through a forward ended, for its row; null before the first one ends. */
export function lastEnd(forward: Pick<PortForwardInfo, 'lastEnd'>, now: number): string | null {
	const end = forward.lastEnd;
	if (!end) return null;
	const when = relative(end.at, now);
	switch (end.by) {
		case 'pod':
			return t('Last connection closed by the pod, {when}', { when });
		case 'client':
			return t('Last connection closed by the client, {when}', { when });
		case 'error':
			return null;
	}
}

/** The kinds a new forward can start from, in the order the dialog lists them; ReplicaSets are left out. */
const TARGET_KINDS = [
	{ group: 'apps', plural: 'deployments' },
	{ group: 'apps', plural: 'statefulsets' },
	{ group: 'apps', plural: 'daemonsets' },
	{ group: '', plural: 'services' },
	{ group: '', plural: 'pods' }
];

/** The kinds of the cluster that a forward can start from, workloads first. */
export function forwardKinds(resources: ResourceInfo[]): ResourceInfo[] {
	return TARGET_KINDS.flatMap(({ group, plural }) => resources.filter((r) => r.group === group && r.plural === plural).slice(0, 1));
}

/** The value of a target in the dialog's select box. */
export function targetKey(target: Pick<ObjectRef, 'resource' | 'name'>): string {
	return `${target.resource.group}/${target.resource.plural}/${target.name}`;
}

/** Found objects as options, grouped by kind in the order of `kinds`, by name within a kind. */
export function targetOptions(hits: SearchHit[], kinds: ResourceInfo[]): SelectOption<string>[] {
	return kinds.flatMap((kind) =>
		hits
			.filter((h) => h.object.resource.group === kind.group && h.object.resource.plural === kind.plural)
			.map((h) => h.object.name)
			.sort((a, b) => a.localeCompare(b))
			.map((name) => ({ value: targetKey({ resource: kind, name }), label: name, group: kind.kind }))
	);
}
