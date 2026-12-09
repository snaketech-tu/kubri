/**
 * The local port last used to forward to a target's port, per context, kept in the browser so
 * the next forward there starts on the same port, favorite or not. The scheme the port spoke
 * is kept with it, to open the forward the right way later.
 */
import type { ObjectRef } from './api';
import { store, stored } from './storage';

const KEY = 'kubri.forwardPorts';
/** Targets remembered; the oldest are forgotten past this many. */
const MAX = 200;

export interface Remembered {
	/** Unset when only the scheme is known, as for a forward on any free port. */
	localPort?: number;
	/** The scheme of the port when it was started, empty for plain TCP; unset when unknown. */
	scheme?: string;
}

type Memory = Record<string, Remembered>;

/** What a forward is remembered by: the context, the target and its port. */
export function memoryKey(context: string, target: Pick<ObjectRef, 'resource' | 'namespace' | 'name'>, remotePort: number): string {
	const { group, plural } = target.resource;
	return `${context}|${group}/${plural}/${target.namespace ?? ''}/${target.name}|${remotePort}`;
}

/**
 * `memory` with `entry` under `key`, as the newest: a local port or scheme not known now stays
 * as it was, and the oldest entries go past `max`.
 */
export function withRemembered(memory: Memory, key: string, entry: Remembered, max = MAX): Memory {
	const old = memory[key] as Remembered | undefined;
	const localPort = entry.localPort ?? old?.localPort;
	const scheme = entry.scheme ?? old?.scheme;
	const value: Remembered = { ...(localPort === undefined ? {} : { localPort }), ...(scheme === undefined ? {} : { scheme }) };
	const others = Object.entries(memory).filter(([k]) => k !== key);
	return Object.fromEntries([...others, [key, value] as const].slice(-max));
}

/** Entries as stored, leaving out any that are not. */
export function parseMemory(text: string | null): Memory {
	let parsed: unknown;
	try {
		parsed = JSON.parse(text ?? '{}');
	} catch {
		return {};
	}
	if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return {};
	const valid = (v: unknown): v is Remembered => {
		const r = v as Partial<Remembered> | null;
		const port = r?.localPort;
		const portOk = port === undefined || (Number.isInteger(port) && port >= 1 && port <= 65535);
		return !!r && portOk && (r.scheme === undefined || typeof r.scheme === 'string');
	};
	return Object.fromEntries(Object.entries(parsed).filter(([, v]) => valid(v)));
}

/** Read once and then kept here, since lists ask for every row. */
let cache: Memory | null = null;

function memory(): Memory {
	cache ??= parseMemory(stored(KEY));
	return cache;
}

// Another tab of the web app may remember forwards too: read again after it does.
if (typeof window !== 'undefined') {
	window.addEventListener('storage', (e) => {
		if (e.key === KEY || e.key === null) cache = null;
	});
}

/**
 * Remembers the local port a forward listens on, and the scheme of its port; either left out
 * (null or undefined) stays as remembered before.
 */
export function rememberForward(
	context: string,
	target: Pick<ObjectRef, 'resource' | 'namespace' | 'name'>,
	ports: { remote: number; local: number | null },
	scheme?: string
) {
	if (!ports.local && scheme === undefined) return;
	const entry: Remembered = { localPort: ports.local || undefined, scheme };
	cache = withRemembered(memory(), memoryKey(context, target, ports.remote), entry);
	store(KEY, JSON.stringify(cache));
}

/** What is remembered of a forward to a target's port, if anything. */
export function recallForward(
	context: string | undefined,
	target: Pick<ObjectRef, 'resource' | 'namespace' | 'name'>,
	remotePort: number
): Remembered | undefined {
	if (!context) return undefined;
	return memory()[memoryKey(context, target, remotePort)];
}

/** Forgets what was read, so the next question reads the browser's storage again; for tests. */
export function forgetCache() {
	cache = null;
}

/**
 * The ports a forward dialog starts with, the local port as last used for that port of the
 * target when it was forwarded before.
 */
export function withRememberedLocal<T extends { remote: number; local: number | null }>(
	context: string | undefined,
	target: Pick<ObjectRef, 'resource' | 'namespace' | 'name'>,
	start: T | null
): T | null {
	const local = start && recallForward(context, target, start.remote)?.localPort;
	return start && local ? { ...start, local } : start;
}
