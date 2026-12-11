import type { Integration, LabelTemplate } from './api';
import { t } from './i18n';

/** How Kubri reaches a tool, as its setting says: found in the cluster, at a URL, or not at all. */
export type ToolMode = 'auto' | 'url' | 'off';

/** The tools whose place the settings can give. */
export type ConfigurableTool = 'prometheus' | 'grafana' | 'loki';

/** The setting's value read as a mode: empty finds the tool, `off` turns it off. */
export function modeOf(value: string): ToolMode {
	if (!value) return 'auto';
	return value.toLowerCase() === 'off' ? 'off' : 'url';
}

/** The setting's value for a mode, with the URL typed for `url`. */
export function valueFor(mode: ToolMode, url: string): string {
	if (mode === 'off') return 'off';
	return mode === 'url' ? url.trim() : '';
}

/**
 * Whether a Grafana at `url` gets the token: only one Kubri asks straight at its URL. One that
 * names a Service, like `http://grafana.monitoring.svc`, is asked through the API server, which
 * takes the kubeconfig's credentials instead.
 */
export function takesToken(url: string): boolean {
	let host: string;
	try {
		host = new URL(url.trim()).hostname;
	} catch {
		return false;
	}
	return !/\.svc(\.cluster\.local)?$/.test(host);
}

/** A tool's state as its card shows it. */
export function toolStatus(item: Integration): { text: string; tone: 'ok' | 'warn' | 'bad' | 'muted' } {
	if (item.source === 'off') return { text: t('Off'), tone: 'muted' };
	if (item.source === 'missing') return { text: t('Not found'), tone: 'muted' };
	if (item.browserOnly) return { text: t('Your browser only'), tone: 'warn' };
	if (item.error) return { text: t('Not answering'), tone: 'bad' };
	const how = item.source === 'settings' ? t('From settings') : t('Found');
	return { text: item.version ? `${how} · ${item.version}` : how, tone: 'ok' };
}

/** What a pod's logs query and dashboard link look like with a template's label names, as an example. */
export function labelPreview(template: LabelTemplate | undefined): { logs: string; dashboard: string } {
	const namespace = template?.namespace || 'namespace';
	const pod = template?.pod || 'pod';
	return {
		logs: `{${namespace}="shop", ${pod}="web-1"}`,
		dashboard: `var-${namespace}=shop&var-${pod}=web-1`
	};
}
