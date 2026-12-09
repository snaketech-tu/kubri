import { describe, expect, it } from 'vitest';
import { SOFT_KEYS, softKeyData } from './softkeys';

describe('softKeyData', () => {
	it('sends control characters for Esc, Tab and Ctrl keys', () => {
		expect(softKeyData('Esc', false)).toBe('\x1b');
		expect(softKeyData('Tab', false)).toBe('\t');
		expect(softKeyData('Ctrl+C', false)).toBe('\x03');
		expect(softKeyData('Ctrl+D', true)).toBe('\x04');
	});

	it('sends arrows in the form the program asked for', () => {
		expect(softKeyData('Up', false)).toBe('\x1b[A');
		expect(softKeyData('Left', false)).toBe('\x1b[D');
		expect(softKeyData('Up', true)).toBe('\x1bOA');
		expect(softKeyData('Right', true)).toBe('\x1bOC');
	});

	it('has data for every key in the row', () => {
		for (const key of SOFT_KEYS) expect(softKeyData(key, false).length).toBeGreaterThan(0);
	});
});
