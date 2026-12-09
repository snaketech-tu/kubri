// How a resource list lays out its cells: which columns hold numbers, the width a metrics
// column keeps before its numbers come, and how many of the rows shown are marked.
import type { Column } from './api';
import { columnWidth } from './columns';
import type { DisplayColumn, MetricColumn } from './list-cells';

/**
 * Columns of numbers, which line up on the right so their digits compare by size: metrics,
 * the counts the cluster sends as numbers, and restarts, which it sends as text.
 */
export function isNumeric(columns: Column[], column: DisplayColumn): boolean {
	if (column.kind === 'metric') return true;
	if (column.kind !== 'cell' || column.age || column.name) return false;
	const type = columns[column.index]?.type;
	return type === 'integer' || type === 'number' || column.label === 'Restarts';
}

/** How many characters a usual reading takes, as `250m`, `1.2 GiB`, `100%` or `12/12`. */
const METRIC_CHARS: Record<MetricColumn['format'], number> = { cpu: 5, memory: 7, percent: 4, pods: 5 };

/**
 * The width in pixels a metrics column keeps while metrics-server has not answered, so the
 * numbers do not move the list when they come; 0 for other columns.
 */
export function metricFloor(column: DisplayColumn): number {
	return column.kind === 'metric' ? Math.round(columnWidth('', ['0'.repeat(METRIC_CHARS[column.format])])) : 0;
}

/** Whether none, some or all of the rows shown are marked, for the box that marks them all. */
export function markState(rows: { key: string }[], marked: ReadonlySet<string>): 'none' | 'some' | 'all' {
	let n = 0;
	for (const row of rows) if (marked.has(row.key)) n++;
	return n === 0 ? 'none' : n === rows.length ? 'all' : 'some';
}
