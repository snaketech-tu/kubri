import { describe, expect, it } from 'vitest';
import type { ConfigSection } from './commands';
import { CATEGORIES, categoriesOf, categoryOf, needsK9s, openCategory, sectionLabel, sectionsOf } from './settings-sections';

const all = { terminal: true, remote: true, k9s: true };
const SECTIONS: ConfigSection[] = [
	'contexts',
	'diffs',
	'changes',
	'start',
	'recent',
	'terminal',
	'remote',
	'agents',
	'explain',
	'appearance',
	'updates',
	'views',
	'files',
	'skins',
	'hotkeys',
	'plugins',
	'aliases'
];

describe('settings sections', () => {
	it('puts every section on exactly one page', () => {
		const placed = CATEGORIES.flatMap((c) => c.sections);
		expect([...placed].sort()).toEqual([...SECTIONS].sort());
		for (const section of SECTIONS) expect(sectionLabel(section)).not.toBe('');
	});

	it('finds the page of a section', () => {
		expect(categoryOf('contexts')).toBe('clusters');
		expect(categoryOf('changes')).toBe('clusters');
		expect(categoryOf('explain')).toBe('ai');
		expect(categoryOf('agents')).toBe('ai');
		expect(categoryOf('appearance')).toBe('general');
		expect(categoryOf('remote')).toBe('remote');
		expect(categoryOf('aliases')).toBe('k9s');
	});

	it('shows Explain before the agents', () => {
		expect(sectionsOf('ai', all)).toEqual(['explain', 'agents']);
	});

	it('leaves out what this Kubri does not offer', () => {
		const none = { terminal: false, remote: false, k9s: false };
		expect(sectionsOf('general', none)).not.toContain('terminal');
		expect(sectionsOf('k9s', none)).toEqual(['views']);
		expect(categoriesOf(none)).toEqual(['general', 'clusters', 'ai', 'k9s']);
		expect(categoriesOf(all)).toEqual(['general', 'clusters', 'ai', 'remote', 'k9s']);
	});

	it('waits for the k9s files only for the sections read from them', () => {
		expect(needsK9s('hotkeys')).toBe(true);
		expect(needsK9s('views')).toBe(false);
		expect(needsK9s('explain')).toBe(false);
		expect(needsK9s('agents')).toBe(false);
	});

	it('opens the page asked for, else the last one, else the first', () => {
		expect(openCategory('explain', 'k9s', all)).toBe('ai');
		expect(openCategory(undefined, 'k9s', all)).toBe('k9s');
		const local = { terminal: true, remote: false, k9s: true };
		expect(openCategory('remote', 'ai', local)).toBe('general');
		expect(openCategory(undefined, 'remote', local)).toBe('general');
	});
});
