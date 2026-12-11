import type { ConfigSection } from './commands';
import { t } from './i18n';

/** The pages of Settings, shown one at a time. */
export type SettingsCategory = 'general' | 'clusters' | 'ai' | 'remote' | 'k9s';

/** Each page with its sections, in the order they show. */
export const CATEGORIES: readonly { id: SettingsCategory; sections: readonly ConfigSection[] }[] = [
	{ id: 'general', sections: ['appearance', 'start', 'recent', 'terminal', 'updates'] },
	{ id: 'clusters', sections: ['contexts', 'diffs', 'changes'] },
	{ id: 'ai', sections: ['explain', 'agents'] },
	{ id: 'remote', sections: ['remote'] },
	{ id: 'k9s', sections: ['views', 'files', 'skins', 'hotkeys', 'plugins', 'aliases'] }
];

/** The sections that show only once the k9s files are read. */
const FROM_K9S: readonly ConfigSection[] = ['files', 'skins', 'hotkeys', 'plugins', 'aliases'];

/** What this Kubri offers, which decides the sections there are. */
export interface Offered {
	/** A terminal on the computer Kubri runs on. */
	terminal: boolean;
	/** Remote access to this Kubri from the user's devices. */
	remote: boolean;
	/** The k9s files, once read. */
	k9s: boolean;
}

/** Whether `section` shows only once the k9s files are read. */
export function needsK9s(section: ConfigSection): boolean {
	return FROM_K9S.includes(section);
}

function offered(section: ConfigSection, offer: Offered): boolean {
	if (section === 'terminal') return offer.terminal;
	if (section === 'remote') return offer.remote;
	return offer.k9s || !needsK9s(section);
}

/** The sections of `category` there are now. */
export function sectionsOf(category: SettingsCategory, offer: Offered): ConfigSection[] {
	return (CATEGORIES.find((c) => c.id === category)?.sections ?? []).filter((s) => offered(s, offer));
}

/** The pages there are now: those without a section are left out. */
export function categoriesOf(offer: Offered): SettingsCategory[] {
	return CATEGORIES.map((c) => c.id).filter((id) => sectionsOf(id, offer).length > 0);
}

/** The page that holds `section`. */
export function categoryOf(section: ConfigSection): SettingsCategory {
	return CATEGORIES.find((c) => c.sections.includes(section))?.id ?? 'general';
}

/** The page to open: the one holding the section asked for, else the one open last, else the first. */
export function openCategory(asked: ConfigSection | undefined, last: SettingsCategory, offer: Offered): SettingsCategory {
	const there = categoriesOf(offer);
	const want = asked ? categoryOf(asked) : last;
	return there.includes(want) ? want : (there[0] ?? 'general');
}

export function categoryLabel(category: SettingsCategory): string {
	switch (category) {
		case 'general':
			return t('General');
		case 'clusters':
			return t('Contexts and changes');
		case 'ai':
			return t('AI');
		case 'remote':
			return t('Remote access');
		case 'k9s':
			return t('k9s and views');
	}
}

export function sectionLabel(section: ConfigSection): string {
	const labels: Record<ConfigSection, () => string> = {
		appearance: () => t('Appearance'),
		start: () => t('On start'),
		recent: () => t('Recent contexts'),
		terminal: () => t('Terminal'),
		updates: () => t('Updates'),
		contexts: () => t('Contexts'),
		diffs: () => t('Dry-run diffs'),
		changes: () => t('What changed'),
		explain: () => t('Explain'),
		agents: () => t('AI agents'),
		remote: () => t('Remote access'),
		views: () => t('Views'),
		files: () => t('k9s files'),
		skins: () => t('Skin'),
		hotkeys: () => t('Hotkeys'),
		plugins: () => t('Plugins'),
		aliases: () => t('Aliases')
	};
	return labels[section]();
}
