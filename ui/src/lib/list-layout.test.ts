import { describe, expect, it } from 'vitest';
import type { Column } from './api';
import { isNumeric, markState, metricFloor } from './list-layout';
import { metricColumns, type DisplayColumn } from './list-cells';

const columns: Column[] = [
	['Name', 'string', 'name'],
	['Ready', 'string', ''],
	['Restarts', 'string', ''],
	['Up-to-date', 'integer', ''],
	['Age', 'date', '']
].map(([name, type, format]) => ({ name, type, format, description: '', priority: 0 }));

const cell = (label: string, index: number, extra: { age?: boolean; name?: boolean } = {}): DisplayColumn => ({
	kind: 'cell',
	label,
	index,
	age: extra.age ?? false,
	name: extra.name ?? false,
	custom: false,
	wideOnly: false
});
function metric(label: string): DisplayColumn {
	const found = metricColumns('pods').find((m) => m.label === label);
	if (!found) throw new Error(`no metric ${label}`);
	return { kind: 'metric', ...found, wideOnly: false };
}

describe('isNumeric', () => {
	it('right-aligns metrics, counts and restarts', () => {
		expect(isNumeric(columns, metric('CPU'))).toBe(true);
		expect(isNumeric(columns, cell('Up-to-date', 3))).toBe(true);
		expect(isNumeric(columns, cell('Restarts', 2))).toBe(true);
	});

	it('keeps names, text, ratios and ages on the left', () => {
		expect(isNumeric(columns, cell('Name', 0, { name: true }))).toBe(false);
		expect(isNumeric(columns, cell('Ready', 1))).toBe(false);
		expect(isNumeric(columns, cell('Age', 4, { age: true }))).toBe(false);
		expect(isNumeric(columns, { kind: 'namespace', label: 'Namespace', index: -1, wideOnly: false })).toBe(false);
	});
});

describe('metricFloor', () => {
	it('keeps room for a usual reading in metrics columns only', () => {
		expect(metricFloor(metric('Mem'))).toBeGreaterThan(metricFloor(metric('CPU')));
		expect(metricFloor(metric('CPU'))).toBeGreaterThan(40);
		expect(metricFloor(cell('Ready', 1))).toBe(0);
	});
});

describe('markState', () => {
	const rows = [{ key: 'a' }, { key: 'b' }];

	it('tells whether none, some or all rows shown are marked', () => {
		expect(markState(rows, new Set())).toBe('none');
		expect(markState(rows, new Set(['a']))).toBe('some');
		expect(markState(rows, new Set(['a', 'b']))).toBe('all');
	});

	it('ignores marks on rows the filter hides', () => {
		expect(markState(rows, new Set(['a', 'b', 'hidden']))).toBe('all');
		expect(markState([{ key: 'a' }], new Set(['hidden']))).toBe('none');
	});

	it('counts no rows as none marked', () => {
		expect(markState([], new Set(['a']))).toBe('none');
	});
});
