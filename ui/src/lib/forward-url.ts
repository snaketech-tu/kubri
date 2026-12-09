/**
 * How to reach a port-forward: the scheme its port speaks, told from the port's appProtocol,
 * name and number, and the address or URL to open or copy.
 */
import type { ObjectRef, PortForwardInfo, ResourceRef } from './api';

/** What a port declares about itself, as a Service or container port does. */
export interface PortHint {
	port: number;
	name?: string | null;
	appProtocol?: string | null;
}

/** The schemes a favorite can be opened with; empty tells it from the port. */
export const SCHEMES = ['http', 'https', 'postgres', 'mysql', 'redis', 'mongodb', 'amqp'] as const;

/** What a favorite keeps as its scheme to be reached at plain host:port, without one. */
export const PLAIN = 'tcp';

/** Schemes by the words that name them in an appProtocol or a port name. */
const BY_WORD: Record<string, string> = {
	http: 'http',
	http2: 'http',
	h2c: 'http',
	ws: 'http',
	web: 'http',
	ui: 'http',
	metrics: 'http',
	dashboard: 'http',
	https: 'https',
	wss: 'https',
	postgres: 'postgres',
	postgresql: 'postgres',
	pg: 'postgres',
	mysql: 'mysql',
	mariadb: 'mysql',
	redis: 'redis',
	mongo: 'mongodb',
	mongodb: 'mongodb',
	amqp: 'amqp',
	rabbitmq: 'amqp',
	// No URL fits these: their clients take host:port.
	grpc: '',
	kafka: '',
	tcp: ''
};

/** Words that say what a port is for rather than how it speaks; a protocol named with them wins. */
const ROLES = new Set(['web', 'ui', 'metrics', 'dashboard']);

/** Schemes by well-known port numbers. */
const BY_PORT: Record<number, string> = {
	80: 'http',
	3000: 'http',
	4200: 'http',
	5000: 'http',
	5173: 'http',
	8000: 'http',
	8080: 'http',
	8081: 'http',
	8888: 'http',
	9090: 'http',
	443: 'https',
	8443: 'https',
	5432: 'postgres',
	3306: 'mysql',
	6379: 'redis',
	27017: 'mongodb',
	5672: 'amqp'
};

/** The scheme a word names, such as `https` in `kubernetes.io/wss` or `https-admin`; undefined when none. */
function schemeOfWord(text: string | null | undefined): string | undefined {
	if (!text) return undefined;
	const word = text.toLowerCase().replace(/^.*\//, '');
	if (Object.hasOwn(BY_WORD, word)) return BY_WORD[word];
	// Port names like `http-metrics` or `tcp-postgres` name the protocol at one end.
	const parts = word.split(/[-_.]/);
	const ends = [parts[0], parts.at(-1) ?? ''].filter((part) => Object.hasOwn(BY_WORD, part));
	// `metrics-https` is HTTPS: a protocol wins over a role.
	const named = ends.sort((a, b) => Number(ROLES.has(a)) - Number(ROLES.has(b))).map((part) => BY_WORD[part]);
	// `tcp-postgres` is Postgres: a scheme wins over plain TCP.
	return named.find(Boolean) ?? named[0];
}

/** The scheme a port says it speaks by its appProtocol or name; undefined when they say nothing. */
function declaredScheme(hint: PortHint): string | undefined {
	return schemeOfWord(hint.appProtocol) ?? schemeOfWord(hint.name);
}

/**
 * The scheme a port speaks, from its appProtocol, its name and then its number; empty when
 * none is known, as for gRPC, Kafka and other plain TCP.
 */
export function inferScheme(hint: PortHint): string {
	return declaredScheme(hint) ?? (Object.hasOwn(BY_PORT, hint.port) ? BY_PORT[hint.port] : '');
}

/**
 * The scheme a favorite was given: undefined to tell it from the port, empty for plain
 * host:port.
 */
export function favoriteScheme(scheme: string | null | undefined): string | undefined {
	return !scheme ? undefined : scheme === PLAIN ? '' : scheme;
}

/** Whether a browser opens this scheme. */
export function isWeb(scheme: string): boolean {
	return scheme === 'http' || scheme === 'https';
}

/**
 * The host to reach a forward at: listening on every address, `localhost` in the desktop app
 * and the server's own name in the browser. IPv6 addresses get brackets.
 */
export function forwardHost(address: string, desktop: boolean, hostname: string): string {
	const host = listensEverywhere(address) ? (desktop ? 'localhost' : hostname) : address || '127.0.0.1';
	return bracketed(host);
}

/** Whether an address is every address: `0.0.0.0`, or `::` however it is written. */
function listensEverywhere(address: string): boolean {
	const bare = address.replace(/^\[|\]$/g, '');
	return bare === '0.0.0.0' || (bare.includes(':') && /^[0:]+$/.test(bare));
}

/** A host as it goes before `:port`, IPv6 addresses in brackets. */
function bracketed(host: string): string {
	return host.includes(':') && !host.startsWith('[') ? `[${host}]` : host;
}

/** An address and port as people read them, such as `127.0.0.1:8080` or `[::1]:8080`. */
export function hostPort(address: string, port: number): string {
	return `${bracketed(address)}:${port}`;
}

/** A path as it follows the address: with one leading slash, or empty. */
export function cleanPath(path: string | null | undefined): string {
	const trimmed = (path ?? '').trim();
	return trimmed ? `/${trimmed.replace(/^\/+/, '')}` : '';
}

/**
 * What to open or copy to reach a forward: a URL with the scheme and path, or plain host:port
 * without a scheme.
 */
export function forwardUrl(host: string, port: number, scheme: string, path = ''): string {
	return scheme ? `${scheme}://${host}:${port}${cleanPath(path)}` : `${host}:${port}`;
}

/**
 * The scheme `port` says it speaks among the ports an object declares, by its appProtocol or
 * name; undefined while the ports load or when nothing says, so its number tells it later.
 */
export function portScheme(ports: PortHint[] | null, port: number): string | undefined {
	const declared = ports?.find((p) => p.port === port);
	return declared ? declaredScheme(declared) : undefined;
}

type Running = Pick<PortForwardInfo, 'context' | 'target'>;

function sameKind(a: ResourceRef, b: ResourceRef) {
	return a.group === b.group && a.plural === b.plural;
}

/** The forwards running in `context` to one object. */
export function forwardsTo<F extends Running>(
	forwards: F[],
	context: string | undefined,
	target: Pick<ObjectRef, 'resource' | 'namespace' | 'name'>
): F[] {
	return forwards.filter(
		(f) =>
			f.context === context &&
			sameKind(f.target.resource, target.resource) &&
			(f.target.namespace ?? '') === (target.namespace ?? '') &&
			f.target.name === target.name
	);
}

/** The objects of a kind that forwards run to in `context`, as `namespace/name`. */
export function forwardedNames(forwards: Running[], context: string | undefined, resource: ResourceRef): Set<string> {
	return new Set(
		forwards
			.filter((f) => f.context === context && sameKind(f.target.resource, resource))
			.map((f) => `${f.target.namespace ?? ''}/${f.target.name}`)
	);
}

/** How the forwards are doing, for a summary: fine, some failing or all failing. */
export function forwardsHealth(forwards: Pick<PortForwardInfo, 'error'>[]): 'ok' | 'warn' | 'bad' {
	const failing = forwards.filter((f) => f.error).length;
	return !failing ? 'ok' : failing < forwards.length ? 'warn' : 'bad';
}

/**
 * The ports of an object with the forwards running to each: those it declares, in order, then
 * ports forwarded that it does not declare.
 */
export function portRows<P extends PortHint, F extends Pick<PortForwardInfo, 'remotePort'>>(
	declared: P[],
	running: F[]
): { port: number; declared?: P; running: F[] }[] {
	const seen = new Set<number>();
	const rows: { port: number; declared?: P; running: F[] }[] = [];
	for (const p of declared) {
		if (seen.has(p.port)) continue;
		seen.add(p.port);
		rows.push({ port: p.port, declared: p, running: running.filter((f) => f.remotePort === p.port) });
	}
	for (const f of running) {
		if (seen.has(f.remotePort)) continue;
		seen.add(f.remotePort);
		rows.push({ port: f.remotePort, running: running.filter((r) => r.remotePort === f.remotePort) });
	}
	return rows;
}
