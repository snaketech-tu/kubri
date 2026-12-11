/**
 * Port-forwards as environment variables, to paste into a `.env` file, a shell or a config:
 * `ORDERS_URL=http://127.0.0.1:20001`, with `ORDERS_HOST` and `ORDERS_PORT` next to it.
 */
import { forwardUrl } from './forward-url';

/** What a forward needs to become variables. */
export interface EnvForward {
	/** The start of the variable names set for it; empty for one made from `name`. */
	env?: string;
	/** The target's name, such as `orders`. */
	name: string;
	remotePort: number;
	/** Where it listens; empty for 127.0.0.1. */
	address: string;
	localPort: number;
	/** How it is reached, as Open and Copy URL do: such as `https`, or empty for host:port; `http` when left out. */
	scheme?: string;
	/** The path a favorite opens, such as `/admin`. */
	path?: string;
}

export type EnvFormat = 'dotenv' | 'json' | 'shell';

/**
 * A variable name made of a text: upper case, with letters, digits and underscores only, and
 * not starting with a digit. `orders-api` becomes `ORDERS_API`.
 */
export function envName(text: string): string {
	const name = text
		.trim()
		.toUpperCase()
		.replace(/[^A-Z0-9]+/g, '_')
		.replace(/^_+|_+$/g, '');
	if (!name) return 'FORWARD';
	return /^\d/.test(name) ? `_${name}` : name;
}

/** The host a program on this computer reaches a forward at. */
function hostOf(address: string): string {
	if (!address || address === '0.0.0.0') return '127.0.0.1';
	return address === '::' ? '::1' : address;
}

/**
 * The variables for forwards, in their order: `<NAME>_URL`, `<NAME>_HOST` and `<NAME>_PORT`.
 * Two forwards that would share a name, like two ports of one Service, get their remote port
 * added to it, and a number after that if they still would.
 */
export function envVariables(forwards: EnvForward[]): [string, string][] {
	const bases = forwards.map((f) => envName(f.env?.trim() || f.name));
	const shared = (base: string) => bases.filter((b) => b === base).length > 1;
	const taken = new Set<string>();
	return forwards.flatMap((f, i) => {
		let name = shared(bases[i]) ? `${bases[i]}_${f.remotePort}` : bases[i];
		for (let n = 2; taken.has(name); n++) name = `${bases[i]}_${f.remotePort}_${n}`;
		taken.add(name);
		const host = hostOf(f.address);
		const url = forwardUrl(host.includes(':') ? `[${host}]` : host, f.localPort, f.scheme ?? 'http', f.path);
		return [
			[`${name}_URL`, url],
			[`${name}_HOST`, host],
			[`${name}_PORT`, String(f.localPort)]
		] as [string, string][];
	});
}

/**
 * A `.env` value: as it is when plain, else in double quotes with `\`, `"` and `$` escaped.
 * Line breaks are left out everywhere, as they would start a variable or command of their own.
 */
function dotenvValue(value: string): string {
	return /^[\w.:/[\]-]*$/.test(value) ? value : `"${value.replace(/[\\"$]/g, '\\$&')}"`;
}

/** A word for a POSIX shell, in single quotes: nothing in them is special but the quote itself. */
function shellValue(value: string): string {
	return `'${value.replace(/'/g, "'\\''")}'`;
}

/** The variables as a `.env` file, a JSON object or `export` lines for a POSIX shell. */
export function envText(forwards: EnvForward[], format: EnvFormat): string {
	const vars = envVariables(forwards).map(([k, v]) => [k, v.replace(/[\r\n]+/g, '')]);
	switch (format) {
		case 'dotenv':
			return vars.map(([k, v]) => `${k}=${dotenvValue(v)}\n`).join('');
		case 'json':
			return `${JSON.stringify(Object.fromEntries(vars), null, 2)}\n`;
		case 'shell':
			// Quoted, as `[` of an IPv6 address would be a pattern to the shell.
			return vars.map(([k, v]) => `export ${k}=${shellValue(v)}\n`).join('');
	}
}
