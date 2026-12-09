import { describe, expect, it } from 'vitest';
import {
	cleanPath,
	forwardedNames,
	forwardHost,
	forwardsHealth,
	forwardsTo,
	forwardUrl,
	favoriteScheme,
	hostPort,
	inferScheme,
	isWeb,
	portRows,
	portScheme
} from './forward-url';

const services = { group: '', version: 'v1', plural: 'services' };
const pods = { group: '', version: 'v1', plural: 'pods' };

describe('the scheme of a port', () => {
	it('comes from well-known port numbers', () => {
		expect(inferScheme({ port: 80 })).toBe('http');
		expect(inferScheme({ port: 8080 })).toBe('http');
		expect(inferScheme({ port: 443 })).toBe('https');
		expect(inferScheme({ port: 8443 })).toBe('https');
		expect(inferScheme({ port: 5432 })).toBe('postgres');
		expect(inferScheme({ port: 6379 })).toBe('redis');
		expect(inferScheme({ port: 3306 })).toBe('mysql');
		expect(inferScheme({ port: 27017 })).toBe('mongodb');
		expect(inferScheme({ port: 5672 })).toBe('amqp');
	});

	it('is none for gRPC, Kafka and unknown TCP ports', () => {
		expect(inferScheme({ port: 50051 })).toBe('');
		expect(inferScheme({ port: 9092 })).toBe('');
		expect(inferScheme({ port: 12345 })).toBe('');
		expect(inferScheme({ port: 8080, name: 'grpc' })).toBe('');
		expect(inferScheme({ port: 9092, name: 'kafka-plain' })).toBe('');
	});

	it('prefers the appProtocol, then the name, to the number', () => {
		expect(inferScheme({ port: 80, appProtocol: 'https' })).toBe('https');
		expect(inferScheme({ port: 80, appProtocol: 'kubernetes.io/wss' })).toBe('https');
		expect(inferScheme({ port: 9000, appProtocol: 'kubernetes.io/h2c' })).toBe('http');
		expect(inferScheme({ port: 8080, name: 'https' })).toBe('https');
		expect(inferScheme({ port: 9000, name: 'http-metrics' })).toBe('http');
		expect(inferScheme({ port: 9000, name: 'tcp-postgres' })).toBe('postgres');
		// A protocol wins over a word for what the port is for.
		expect(inferScheme({ port: 9000, name: 'metrics-https' })).toBe('https');
		expect(inferScheme({ port: 9000, name: 'web-https' })).toBe('https');
		expect(inferScheme({ port: 9000, name: 'https-web' })).toBe('https');
		expect(inferScheme({ port: 9000, name: 'HTTPS' })).toBe('https');
		// A name that says nothing leaves the number to tell.
		expect(inferScheme({ port: 443, name: 'main' })).toBe('https');
		expect(inferScheme({ port: 443, name: 'constructor' })).toBe('https');
	});

	it('is looked up among the ports an object declares, by what they say of themselves', () => {
		const declared = [{ port: 8080, name: 'grpc' }, { port: 9000, name: 'web' }, { port: 5432, name: 'main' }];
		expect(portScheme(declared, 8080)).toBe('');
		expect(portScheme(declared, 9000)).toBe('http');
		// Unknown while the ports load, and when a port says nothing: its number tells later.
		expect(portScheme(declared, 5432)).toBeUndefined();
		expect(portScheme(declared, 443)).toBeUndefined();
		expect(portScheme(null, 8080)).toBeUndefined();
	});

	it('of a favorite is told from the port, chosen, or none for plain host:port', () => {
		expect(favoriteScheme(undefined)).toBeUndefined();
		expect(favoriteScheme('')).toBeUndefined();
		expect(favoriteScheme('https')).toBe('https');
		expect(favoriteScheme('tcp')).toBe('');
	});

	it('opens in a browser only for HTTP', () => {
		expect(isWeb('http')).toBe(true);
		expect(isWeb('https')).toBe(true);
		expect(isWeb('postgres')).toBe(false);
		expect(isWeb('')).toBe(false);
	});
});

describe('the address of a forward', () => {
	it('is localhost on the desktop and the server name in the browser when it listens everywhere', () => {
		expect(forwardHost('0.0.0.0', true, 'kubri.example')).toBe('localhost');
		expect(forwardHost('::', false, 'kubri.example')).toBe('kubri.example');
		expect(forwardHost('127.0.0.1', false, 'kubri.example')).toBe('127.0.0.1');
		expect(forwardHost('', true, 'x')).toBe('127.0.0.1');
		expect(forwardHost('::0', true, 'x')).toBe('localhost');
		expect(forwardHost('0:0:0:0:0:0:0:0', true, 'x')).toBe('localhost');
		expect(forwardHost('[::]', false, 'kubri.example')).toBe('kubri.example');
		expect(forwardHost('::1', true, 'x')).toBe('[::1]');
	});

	it('puts IPv6 addresses in brackets', () => {
		expect(forwardHost('::1', true, 'x')).toBe('[::1]');
		expect(forwardHost('[::1]', true, 'x')).toBe('[::1]');
		expect(hostPort('::1', 8080)).toBe('[::1]:8080');
		expect(hostPort('127.0.0.1', 8080)).toBe('127.0.0.1:8080');
	});

	it('is a URL with a scheme, or host:port without one', () => {
		expect(forwardUrl('127.0.0.1', 8080, 'http')).toBe('http://127.0.0.1:8080');
		expect(forwardUrl('127.0.0.1', 8443, 'https', 'admin')).toBe('https://127.0.0.1:8443/admin');
		expect(forwardUrl('127.0.0.1', 5432, 'postgres', '/shop')).toBe('postgres://127.0.0.1:5432/shop');
		expect(forwardUrl('127.0.0.1', 50051, '')).toBe('127.0.0.1:50051');
		expect(forwardUrl('127.0.0.1', 50051, '', '/ignored')).toBe('127.0.0.1:50051');
	});

	it('takes paths with one leading slash', () => {
		expect(cleanPath('')).toBe('');
		expect(cleanPath('  ')).toBe('');
		expect(cleanPath(undefined)).toBe('');
		expect(cleanPath('swagger')).toBe('/swagger');
		expect(cleanPath('//admin/')).toBe('/admin/');
	});
});

describe('forwards to an object', () => {
	const forwards = [
		{ id: 1, context: 'dev', target: { resource: services, namespace: 'shop', name: 'web' }, remotePort: 80, error: null },
		{ id: 2, context: 'dev', target: { resource: services, namespace: 'shop', name: 'web' }, remotePort: 9090, error: 'refused' },
		{ id: 3, context: 'prod', target: { resource: services, namespace: 'shop', name: 'web' }, remotePort: 80, error: null },
		{ id: 4, context: 'dev', target: { resource: pods, namespace: 'shop', name: 'web' }, remotePort: 80, error: null }
	];

	it('are those of the context, the kind and the name', () => {
		expect(forwardsTo(forwards, 'dev', { resource: services, namespace: 'shop', name: 'web' }).map((f) => f.id)).toEqual([1, 2]);
		expect(forwardsTo(forwards, 'dev', { resource: services, namespace: 'other', name: 'web' })).toEqual([]);
		expect(forwardsTo(forwards, undefined, { resource: services, namespace: 'shop', name: 'web' })).toEqual([]);
	});

	it('mark the rows of a list by namespace and name', () => {
		expect([...forwardedNames(forwards, 'dev', services)]).toEqual(['shop/web']);
		expect([...forwardedNames(forwards, 'prod', pods)]).toEqual([]);
	});

	it('are listed by port: declared ports first, then those forwarded only', () => {
		const running = forwardsTo(forwards, 'dev', { resource: services, namespace: 'shop', name: 'web' });
		const rows = portRows([{ port: 80, name: 'http' }, { port: 443, name: 'https' }, { port: 80, name: 'again' }], running);
		expect(rows.map((r) => [r.port, r.declared?.name, r.running.map((f) => f.id)])).toEqual([
			[80, 'http', [1]],
			[443, 'https', []],
			[9090, undefined, [2]]
		]);
	});

	it('are fine, partly failing or all failing', () => {
		expect(forwardsHealth([])).toBe('ok');
		expect(forwardsHealth([{ error: null }])).toBe('ok');
		expect(forwardsHealth([{ error: null }, { error: 'refused' }])).toBe('warn');
		expect(forwardsHealth([{ error: 'refused' }])).toBe('bad');
	});
});
