/**
 * Long lists whose rows differ in height, such as wrapped log lines, render only the rows in view
 * and a few around them. The rows on screen are measured; the others count with a typical height.
 */

/** Where each of `count` rows starts: row i at `starts[i]`, and `starts[count]` is the height of them all. */
export function rowStarts(count: number, height: (row: number) => number): Float64Array {
	const starts = new Float64Array(count + 1);
	for (let i = 0; i < count; i++) starts[i + 1] = starts[i] + height(i);
	return starts;
}

/** The row at a position: the last one that starts at or above it. */
export function rowAt(starts: ArrayLike<number>, y: number): number {
	let low = 0;
	let high = Math.max(0, starts.length - 2);
	while (low < high) {
		const mid = (low + high + 1) >> 1;
		if (starts[mid] <= y) low = mid;
		else high = mid - 1;
	}
	return low;
}

/**
 * The rows to render, from `first` up to but not including `last`: those between `top` and
 * `bottom`, `overscan` more on either side, and every row from there to the rows in `keep`, such as
 * the ends of a text selection, which would end if its rows left the page.
 */
export function windowOf(
	starts: ArrayLike<number>,
	view: { top: number; bottom: number },
	overscan: number,
	keep: readonly number[] = []
): { first: number; last: number } {
	const count = starts.length - 1;
	if (count <= 0) return { first: 0, last: 0 };
	let first = Math.max(0, rowAt(starts, view.top) - overscan);
	let last = Math.min(count, rowAt(starts, view.bottom) + 1 + overscan);
	for (const row of keep) {
		if (row < 0 || row >= count) continue;
		first = Math.min(first, row);
		last = Math.max(last, row + 1);
	}
	return { first, last };
}

/**
 * The heights known with those just measured, as `[id, height]`, or null when none changed. A
 * `fresh` start forgets the known ones, as when rows are drawn differently.
 */
export function noteHeights(
	known: ReadonlyMap<number, number>,
	measured: readonly (readonly [number, number])[],
	fresh = false
): Map<number, number> | null {
	if (!fresh && measured.every(([id, height]) => known.get(id) === height)) return null;
	const next = new Map(fresh ? [] : known);
	for (const [id, height] of measured) next.set(id, height);
	return next;
}

/** Only the heights of the rows in `ids`, so that rows long gone do not pile up. */
export function keepHeights(known: ReadonlyMap<number, number>, ids: readonly number[]): Map<number, number> {
	const next = new Map<number, number>();
	for (const id of ids) {
		const height = known.get(id);
		if (height !== undefined) next.set(id, height);
	}
	return next;
}

/**
 * The row at the top of a view scrolled to `y`, and how far into it the view starts. Scrolling to
 * its start plus that offset after rows above it changed height keeps the view where it was.
 */
export function anchorOf(starts: ArrayLike<number>, y: number): { row: number; offset: number } {
	const row = rowAt(starts, y);
	return { row, offset: y - starts[row] };
}
