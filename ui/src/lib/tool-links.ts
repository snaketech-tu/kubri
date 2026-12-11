import type { Integration, Integrations } from './api';

/** The tools the Overview opens in the browser, in the order it shows them. */
export type BrowserTool = 'grafana' | 'prometheus' | 'alertmanager' | 'loki' | 'argocd';

const ORDER: BrowserTool[] = ['grafana', 'prometheus', 'alertmanager', 'loki', 'argocd'];

/** Whether the browser can open `item`: it is on and answers, or only the browser reaches it. */
export function opensInBrowser(item: Integration | undefined): boolean {
	if (!item || (item.source !== 'found' && item.source !== 'settings') || !item.endpoint) return false;
	return !item.error || !!item.browserOnly;
}

/** The tools to link to. Loki has no page of its own: its logs open in Grafana's Explore. */
export function browserTools(found: Integrations | null): BrowserTool[] {
	const item = (id: BrowserTool) => found?.items.find((i) => i.id === id);
	const grafana = opensInBrowser(item('grafana'));
	return ORDER.filter((id) => {
		if (id !== 'loki') return opensInBrowser(item(id));
		const loki = item('loki');
		return grafana && (loki?.source === 'found' || loki?.source === 'settings');
	});
}
