import { describe, expect, it } from 'vitest';
import { anchorOf, keepHeights, noteHeights, rowAt, rowStarts, windowOf } from './windowing';

describe('rowStarts', () => {
	it('adds up the heights', () => {
		expect([...rowStarts(3, (i) => [10, 20, 30][i])]).toEqual([0, 10, 30, 60]);
	});

	it('is a single zero for no rows', () => {
		expect([...rowStarts(0, () => 10)]).toEqual([0]);
	});
});

describe('rowAt', () => {
	const starts = rowStarts(4, () => 10);

	it('finds the row a position falls in', () => {
		expect(rowAt(starts, 0)).toBe(0);
		expect(rowAt(starts, 9.5)).toBe(0);
		expect(rowAt(starts, 10)).toBe(1);
		expect(rowAt(starts, 35)).toBe(3);
	});

	it('stays within the rows', () => {
		expect(rowAt(starts, -50)).toBe(0);
		expect(rowAt(starts, 500)).toBe(3);
		expect(rowAt(rowStarts(0, () => 10), 5)).toBe(0);
	});
});

describe('windowOf', () => {
	const starts = rowStarts(1000, () => 20);

	it('takes the rows in view and some around them', () => {
		expect(windowOf(starts, { top: 2000, bottom: 2400 }, 5)).toEqual({ first: 95, last: 126 });
	});

	it('stops at the ends of the list', () => {
		expect(windowOf(starts, { top: 0, bottom: 400 }, 5)).toEqual({ first: 0, last: 26 });
		expect(windowOf(starts, { top: 19_800, bottom: 20_400 }, 5)).toEqual({ first: 985, last: 1000 });
	});

	it('keeps the rows asked for and those between them and the view', () => {
		expect(windowOf(starts, { top: 2000, bottom: 2400 }, 5, [40, 300])).toEqual({ first: 40, last: 301 });
		expect(windowOf(starts, { top: 2000, bottom: 2400 }, 5, [-1, 5000])).toEqual({ first: 95, last: 126 });
	});

	it('has nothing to show without rows', () => {
		expect(windowOf(rowStarts(0, () => 20), { top: 0, bottom: 400 }, 5)).toEqual({ first: 0, last: 0 });
	});

	it('follows rows of different heights', () => {
		const mixed = rowStarts(5, (i) => (i === 1 ? 200 : 20));
		expect(windowOf(mixed, { top: 100, bottom: 150 }, 0)).toEqual({ first: 1, last: 2 });
	});
});

describe('noteHeights', () => {
	const known = new Map([
		[1, 20],
		[2, 40]
	]);

	it('adds and updates heights', () => {
		expect([...(noteHeights(known, [[2, 60], [3, 20]]) ?? [])]).toEqual([
			[1, 20],
			[2, 60],
			[3, 20]
		]);
	});

	it('says when nothing changed', () => {
		expect(noteHeights(known, [[1, 20]])).toBeNull();
		expect(noteHeights(known, [])).toBeNull();
	});

	it('forgets the known heights on a fresh start', () => {
		expect([...(noteHeights(known, [[1, 20]], true) ?? [])]).toEqual([[1, 20]]);
	});
});

describe('keepHeights', () => {
	it('keeps only the rows asked for', () => {
		const known = new Map([
			[1, 20],
			[2, 40],
			[3, 60]
		]);
		expect([...keepHeights(known, [3, 1, 9])]).toEqual([
			[3, 60],
			[1, 20]
		]);
	});
});

describe('anchorOf', () => {
	it('finds the row at the top and how far into it the view starts', () => {
		expect(anchorOf(rowStarts(10, () => 20), 130)).toEqual({ row: 6, offset: 10 });
		expect(anchorOf(rowStarts(0, () => 20), 0)).toEqual({ row: 0, offset: 0 });
	});

	it('keeps the view on its row when rows above it change height', () => {
		const before = rowStarts(100, () => 20);
		const anchor = anchorOf(before, 1015);
		const after = rowStarts(100, (i) => (i < 30 ? 60 : 20));
		expect(after[anchor.row] + anchor.offset - (before[anchor.row] + anchor.offset)).toBe(30 * 40);
		expect(anchorOf(after, after[anchor.row] + anchor.offset)).toEqual(anchor);
	});
});

describe('windowing rows of different heights', () => {
	// Rows 0 to 999 are one line high, 1000 to 1200 three: a wrapped log with a burst of long lines.
	const real = (row: number) => (row >= 1000 && row <= 1200 ? 57 : 19);
	const COUNT = 1500;

	/** Renders, measures what was rendered and renders again, as the log does, until nothing changes. */
	function settle(scrollTop: number, keepAnchor: boolean) {
		let heights = new Map<number, number>();
		let starts = rowStarts(COUNT, (i) => heights.get(i) ?? 19);
		let top = scrollTop;
		let anchor = anchorOf(starts, top);
		for (let pass = 1; pass <= 50; pass++) {
			const { first, last } = windowOf(starts, { top, bottom: top + 400 }, 30);
			const measured = Array.from({ length: last - first }, (_, i) => [first + i, real(first + i)] as const);
			const next = noteHeights(heights, measured);
			if (!next) return { pass, first, last, top, starts };
			heights = next;
			starts = rowStarts(COUNT, (i) => heights.get(i) ?? 19);
			if (keepAnchor) top = starts[anchor.row] + anchor.offset;
			anchor = anchorOf(starts, top);
		}
		throw new Error('never settled');
	}

	it('settles on a window when the rows in view are taller than the rest', () => {
		const { pass, first, last } = settle(20_000, false);
		expect(pass).toBeLessThan(10);
		expect(first).toBeGreaterThan(900);
		expect(last).toBeLessThan(1200);
	});

	it('keeps the row at the top of the view in place while rows are measured', () => {
		const start = anchorOf(rowStarts(COUNT, () => 19), 20_000);
		const { pass, top, starts } = settle(20_000, true);
		expect(pass).toBeLessThan(10);
		expect(anchorOf(starts, top)).toEqual(start);
	});
});
