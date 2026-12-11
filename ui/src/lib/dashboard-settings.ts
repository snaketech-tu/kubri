/**
 * The dashboards and fixed values a context's settings give Grafana, as the Grafana dialog
 * edits them. The core checks and normalizes them again when they are saved.
 */

/** Reads `cluster=prod-eu, env=prod` (commas or new lines between them) as variables and values. */
export function parseValues(text: string): Record<string, string> {
	const values: Record<string, string> = {};
	for (const part of text.split(/[,\n]/)) {
		const at = part.indexOf('=');
		if (at < 0) continue;
		const name = part.slice(0, at).trim().replace(/^var-/, '');
		if (name) values[name] = part.slice(at + 1).trim();
	}
	return values;
}

/** Writes variables and values the way `parseValues` reads them. */
export function formatValues(values: Partial<Record<string, string>> | undefined): string {
	return Object.entries(values ?? {})
		.map(([name, value]) => `${name}=${value ?? ''}`)
		.join(', ');
}

/** A pasted dashboard's name, from its address: `/d/uid/k8s-pods` gives `k8s pods`. */
export function dashboardTitle(address: string): string {
	try {
		const segments = new URL(address).pathname.split('/');
		const at = segments.indexOf('d');
		const slug = at < 0 ? '' : (segments[at + 2] ?? '');
		return (slug || segments[at + 1] || address).replaceAll('-', ' ');
	} catch {
		return address;
	}
}
