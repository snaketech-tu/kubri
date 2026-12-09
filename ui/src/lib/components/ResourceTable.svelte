<script lang="ts">
	import type { Snippet } from 'svelte';
	import { tick, untrack } from 'svelte';
	import type { SvelteSet } from 'svelte/reactivity';
	import type { Row } from '../api';
	import { forwardedNames } from '../forward-url';
	import { t } from '../i18n';
	import { limitShare, limitSuffix, limitsHint } from '../limits';
	import { cellText, headerHint, isNameColumn, NOTHING, pressure, shownLabel, statusIcon, strains, tone, usageColumn, type CellSource, type DisplayColumn } from '../list-cells';
	import { isNumeric, markState, metricFloor } from '../list-layout';
	import { roving } from '../roving';
	import { app } from '../state.svelte';
	import type { SortState } from '../table';
	import Icon from './Icon.svelte';
	import RowSpark from './RowSpark.svelte';

	let {
		rows,
		columns,
		cells,
		cursor,
		selection,
		sort,
		nameMax,
		markWidth,
		stale,
		measuring,
		checkWidth = $bindable(0),
		room = $bindable(0),
		onpick,
		onenter,
		onopen,
		onmark,
		onmarkall,
		onmenu,
		onsort,
		after
	}: {
		rows: Row[];
		/** The columns drawn, after those that do not fit are left out. */
		columns: DisplayColumn[];
		cells: CellSource;
		/** The index of the row under the cursor. */
		cursor: number;
		selection: SvelteSet<string>;
		sort: SortState;
		/** How wide a name may be before it is cut short, when the columns are fitted. */
		nameMax: number | null;
		markWidth: number;
		/** The rows are from before the list was left, until the cluster sends them again. */
		stale: boolean;
		/** metrics-server has not answered yet: its cells wait quietly, in columns as wide as their numbers will be. */
		measuring: boolean;
		/** The mark column's width, where the name sticks when the list scrolls sideways. */
		checkWidth?: number;
		/** The width the table has, to leave out the columns that matter least when it is narrow. */
		room?: number;
		onpick: (row: Row) => void;
		onenter: (row: Row) => void;
		onopen: (row: Row) => void;
		onmark: (row: Row) => void;
		/** Marks every row shown, or unmarks them. */
		onmarkall: (marked: boolean) => void;
		onmenu: (row: Row, x: number, y: number, align?: 'left' | 'right', column?: DisplayColumn) => void;
		onsort: (index: number) => void;
		/** What follows the table, such as a word when it is empty. */
		after?: Snippet;
	} = $props();

	let scroller = $state<HTMLDivElement>();
	/** Rows a port-forward runs to, as `namespace/name`, for a mark next to their name; none in a snapshot. */
	const forwarded = $derived(forwardedNames(app.forwards, app.cluster && !app.cluster.snapshot ? app.cluster.context : undefined, cells.resource));

	/** The last row was touched rather than clicked: a tap opens it, as a double click would be awkward. */
	let touched = false;

	/** Whether a click landed in the mark's cell, which marks the row instead of picking it. */
	function inMark(e: MouseEvent): boolean {
		return e.target instanceof Element && e.target.closest('td.check') !== null;
	}

	// Long lists render only the rows in view and a few around them, so 10,000 pods stay quick.
	const WINDOWED_FROM = 300;
	const OVERSCAN = 20;
	let scrollTop = $state(0);
	let viewHeight = $state(800);
	let rowHeight = $state(41);
	const windowed = $derived(rows.length > WINDOWED_FROM);
	const first = $derived(windowed ? Math.max(0, Math.floor(scrollTop / rowHeight) - OVERSCAN) : 0);
	const last = $derived(
		windowed ? Math.min(rows.length, Math.ceil((scrollTop + viewHeight) / rowHeight) + OVERSCAN) : rows.length
	);
	const shown = $derived(windowed ? rows.slice(first, last) : rows);
	/** How many of the rows shown are marked, for the box in the header. */
	const marks = $derived(markState(rows, selection));

	// Rows are as high as the zoom and font make them.
	$effect(() => {
		if (!shown.length) return;
		const height = scroller?.querySelector('tbody tr.row')?.getBoundingClientRect().height;
		if (height) untrack(() => (rowHeight = height));
	});

	/** Where the cursor row's menu opens from the keys: below its ⋯ button. */
	export function cursorMenuPoint(): { x: number; y: number } | null {
		const rect = scroller?.querySelector('tr.cursor td.more button')?.getBoundingClientRect();
		return rect ? { x: rect.right, y: rect.bottom + 4 } : null;
	}

	/** Scrolls the row under the cursor into view, so a command never acts on a row out of sight. */
	export function revealCursor() {
		if (windowed && scroller) {
			const head = scroller.querySelector('thead')?.getBoundingClientRect().height ?? 0;
			const top = cursor * rowHeight;
			if (top < scroller.scrollTop) scroller.scrollTop = top;
			else if (top + rowHeight > scroller.scrollTop + scroller.clientHeight - head)
				scroller.scrollTop = top + rowHeight - scroller.clientHeight + head;
		}
		return tick().then(() => scroller?.querySelector('tr.cursor')?.scrollIntoView({ block: 'nearest' }));
	}

	/** Gives the list the keys, without scrolling. */
	export function focus() {
		scroller?.focus({ preventScroll: true });
	}
</script>

<!-- One stop for Tab: the arrow keys move in the list, Space marks, Shift+F10 opens the row's menu. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<div
	class="table-wrap"
	tabindex="0"
	aria-label={t('{kind} list', { kind: cells.resource.kind })}
	bind:this={scroller}
	bind:clientHeight={viewHeight}
	bind:clientWidth={room}
	onscroll={() => (scrollTop = scroller?.scrollTop ?? 0)}
>
	<table class:stale aria-rowcount={windowed ? rows.length + 1 : undefined} style:--check-width="{markWidth}px">
		<thead>
			<tr {@attach roving({ items: 'input.all, button.sort', orientation: 'horizontal' })}>
				<th class="check" bind:offsetWidth={checkWidth}>
					<label title="{t('Mark all')} (Ctrl+A)">
						<input
							type="checkbox"
							class="all"
							aria-label={t('Mark all')}
							checked={marks === 'all'}
							disabled={!rows.length}
							{@attach (box: HTMLInputElement) => {
								box.indeterminate = marks === 'some';
							}}
							onclick={() => onmarkall(marks !== 'all')}
						/>
					</label>
				</th>
				{#each columns as column (column.label + column.index)}
					<th
						class:numeric={isNumeric(cells.columns, column)}
						style:min-width={metricFloor(column) ? `${metricFloor(column)}px` : null}
						class:name={isNameColumn(column)}
						class:sorted={sort.column === column.index}
						aria-sort={sort.column === column.index ? (sort.descending ? 'descending' : 'ascending') : 'none'}
					>
						<button class="sort" onclick={() => onsort(column.index)} title={headerHint(column)}>
							{shownLabel(column)}
							<span class="arrow" aria-hidden="true">
								{sort.column === column.index ? (sort.descending ? '↓' : '↑') : '↕'}
							</span>
						</button>
					</th>
				{/each}
				<th class="more" aria-label={t('Actions')}></th>
			</tr>
		</thead>
		<tbody>
			{#if first > 0}
				<tr class="spacer" aria-hidden="true" style:height="{first * rowHeight}px"><td colspan={columns.length + 2}></td></tr>
			{/if}
			{#each shown as row, j (row.key)}
				{@const i = first + j}
				<tr
					class="row"
					aria-rowindex={windowed ? i + 2 : undefined}
					class:cursor={i === cursor}
					class:checked={selection.has(row.key)}
					onpointerdown={(e) => (touched = e.pointerType === 'touch')}
					onclick={(e) => {
						// The mark's cell marks the row: its label passes the click on to the box.
						if (inMark(e)) return;
						if (touched) onopen(row);
						else onpick(row);
					}}
					ondblclick={(e) => !inMark(e) && onenter(row)}
					oncontextmenu={(e) => {
						e.preventDefault();
						onmenu(row, e.clientX, e.clientY);
					}}
					onmousedown={(e) => {
						// A double click opens the row; it should not also select a word. Dragging still selects.
						if (e.detail > 1) e.preventDefault();
					}}
				>
					<td class="check">
						<!-- The whole cell marks the row, so a finger need not hit the box itself. -->
						<label>
							<input
								type="checkbox"
								tabindex="-1"
								aria-label={t('Mark {name}', { name: row.name })}
								checked={selection.has(row.key)}
								onclick={(e) => {
									e.stopPropagation();
									onmark(row);
								}}
							/>
						</label>
					</td>
					{#each columns as column (column.label + column.index)}
						{@const raw = cellText(cells, row, column)}
						{@const text = column.kind === 'cell' && !column.name && NOTHING.test(raw) ? '—' : raw}
						{@const color = tone(cells, row, column, raw)}
						{@const measure = usageColumn(cells, column)}
						{@const usage = measure ? cells.usage(row.namespace, row.name) : undefined}
						{@const hint = column.kind === 'metric' && (column.label === 'CPU' || column.label === 'Mem')
							? [pressure(cells, row, column.label === 'CPU' ? 'cpu' : 'memory')?.hint, measure && limitsHint(usage, measure)].filter(Boolean).join('\n') || undefined
							: undefined}
						{@const icon = statusIcon(column, color)}
						<td
							oncontextmenu={(e) => {
								e.preventDefault();
								e.stopPropagation();
								onmenu(row, e.clientX, e.clientY, 'left', column);
							}}
							class={color}
							class:wrap={column.kind === 'cell' && column.label === 'Message'}
							title={hint ??
								(column.kind === 'cell' && column.label === 'Schedule' && cells.resource.kind === 'CronJob'
									? String(row.cells[column.index] ?? '')
									: undefined)}
							class:name={column.kind === 'cell' && column.name}
							style:max-width={isNameColumn(column) && nameMax ? `${nameMax}px` : null}
							class:muted={column.kind === 'namespace' || (column.kind === 'cell' && column.age)}
							class:numeric={isNumeric(cells.columns, column)}
							class:limited={measure && limitSuffix(usage, measure)}
						>
							{#if column.kind === 'production'}
								{@const rule = app.productionRuleOf(row.name, row.labels)}
								{@const byRule = !!rule && rule.by !== 'name'}
								<button
									class="production"
									tabindex="-1"
									class:on={!!rule}
									class:ruled={byRule}
									aria-pressed={!!rule}
									title={byRule
										? t('Production by the rule {rule}. Change it in the context settings.', { rule: rule.rule })
										: rule
											? t('Production: a red marker, typed names before deleting, and no changes by AI agents. Click to unmark.')
											: t('Mark {name} as production', { name: row.name })}
									onclick={(e) => {
										e.stopPropagation();
										if (byRule) {
											app.toast(t('Production by the rule {rule}. Change it in the context settings.', { rule: rule.rule }));
											return;
										}
										const names = selection.has(row.key) && selection.size > 1 ? rows.filter((r) => selection.has(r.key)).map((r) => r.name) : [row.name];
										void app.setProductionNamespace(names, !rule);
									}}
									ondblclick={(e) => e.stopPropagation()}
								>
									<Icon name="shield" size={13} />
									{#if rule}<span>{rule.by === 'name' ? t('Production') : rule.rule}</span>{:else}<span class="mark">{t('Mark')}</span>{/if}
								</button>
							{:else if column.kind === 'cell' && column.name}
								{@const isForwarded = forwarded.has(`${row.namespace ?? ''}/${row.name}`)}
								<button
									class="open"
									class:forwarded={isForwarded}
									tabindex="-1"
									title={t('Describe {name}', { name: row.name })}
									onclick={(e) => {
										e.stopPropagation();
										// The second click of a double click opens nothing again: the row's double click drills down.
										if (e.detail < 2) onopen(row);
									}}>{text}</button
								>{#if isForwarded}<span class="forward-mark" role="img" aria-label={t('Port-forwarded')} title={t('Port-forwarded')}
										><Icon name="forward" size={12} /></span
									>{/if}
							{:else if icon}
								<span class="status"
									><Icon name={icon} size={15} />{text}{#each strains(cells, row) as strain (strain.label)}<span class="strain" title={strain.hint}
											>{strain.label}</span
										>{/each}</span
								>
							{:else if column.kind === 'cell' && column.label === 'Message'}
								<span class="clamp" title={text}>{text}</span>
							{:else if column.kind === 'metric' && measuring}
								<span class="measuring" role="img" aria-label={t('Measuring…')} title={t('Measuring…')}></span>
							{:else if column.kind === 'metric' && (column.label === 'CPU' || column.label === 'Mem')}
								{@const trail = cells.trail(row.namespace, row.name)}
								<span class="reading">{text}</span>{#if measure && limitSuffix(usage, measure)}
									{@const share = limitShare(usage, measure) ?? 0}
									<span class="limit">{limitSuffix(usage, measure)}</span><span
										class="fill"
										class:full={share >= 0.9}
										style:--share="{Math.round(share * 100)}%"
										aria-hidden="true"
									></span>
								{/if}{#if trail}<RowSpark
										values={column.label === 'CPU' ? trail.cpu : trail.memory}
										label={t('{column} of {name}', { column: column.label, name: row.name })}
									/>{/if}
							{:else}
								{text}
							{/if}
						</td>
					{/each}
					<td class="more">
						<button
							tabindex="-1"
							aria-label={t('Actions for {name}', { name: row.name })}
							title={t('Actions (right click, Shift+F10)')}
							onclick={(e) => {
								e.stopPropagation();
								const rect = e.currentTarget.getBoundingClientRect();
								onmenu(row, rect.right, rect.bottom + 4, 'right');
							}}
							ondblclick={(e) => e.stopPropagation()}>⋯</button
						>
					</td>
				</tr>
			{/each}
			{#if last < rows.length}
				<tr class="spacer" aria-hidden="true" style:height="{(rows.length - last) * rowHeight}px"
					><td colspan={columns.length + 2}></td></tr
				>
			{/if}
		</tbody>
	</table>
	{@render after?.()}
</div>

<style>
	button.production {
		display: inline-flex;
		align-items: center;
		gap: 5px;
		max-width: 100%;
		padding: 2px 9px 2px 7px;
		border: 1px solid transparent;
		border-radius: 999px;
		background: none;
		color: var(--text-muted);
		font-size: 12px;
		font-weight: 500;
		white-space: nowrap;
	}
	button.production span {
		overflow: hidden;
		text-overflow: ellipsis;
	}
	/* Unmarked rows show only the shield until the row is pointed at, so the column stays calm. */
	button.production .mark {
		opacity: 0;
	}
	tr:hover button.production .mark,
	tr.cursor button.production .mark,
	button.production:focus-visible .mark {
		opacity: 1;
	}
	button.production:not(.on):hover {
		border-color: var(--border);
		color: var(--text);
	}
	button.production.on {
		background: color-mix(in srgb, var(--bad) 12%, var(--surface-1));
		color: var(--bad);
	}
	button.production.ruled {
		background: none;
		border-color: color-mix(in srgb, var(--bad) 30%, var(--border));
	}
	button.production.on:not(.ruled):hover {
		border-color: color-mix(in srgb, var(--bad) 40%, transparent);
	}
	table.stale tbody {
		opacity: 0.55;
	}
	/* What the pod may use at most, after its use, and how full that is as a thin bar. */
	.limit {
		margin-left: 0.4ch;
		color: var(--text-muted);
		font-size: 0.92em;
	}
	td.limited {
		position: relative;
	}
	.fill {
		position: absolute;
		left: 8px;
		right: 8px;
		bottom: 5px;
		height: 2px;
		border-radius: 1px;
		background: linear-gradient(to right, var(--fill-color) var(--share), var(--border-subtle) var(--share));
		--fill-color: color-mix(in srgb, var(--text-muted) 70%, transparent);
	}
	.fill.full {
		--fill-color: var(--bad);
	}
	.table-wrap {
		flex: 1;
		min-height: 0;
		overflow: auto;
		outline: none;
	}
	.table-wrap:focus {
		outline: none;
	}
	.table-wrap:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: -2px;
	}
	table {
		width: 100%;
		border-collapse: collapse;
		font-size: 13px;
	}
	th {
		position: sticky;
		top: 0;
		z-index: 1;
		padding: 0 8px;
		background: var(--surface-1);
		border-bottom: 1px solid var(--border);
		text-align: left;
		font-size: 12px;
		font-weight: 600;
		color: var(--text-muted);
		white-space: nowrap;
	}
	.sort {
		display: inline-flex;
		align-items: center;
		gap: 3px;
		padding: 9px 0;
		border: none;
		background: none;
		color: inherit;
		font: inherit;
	}
	th:hover,
	th.sorted {
		color: var(--text);
	}
	.arrow {
		font-size: 10px;
		opacity: 0.45;
	}
	th.sorted .arrow {
		opacity: 1;
	}
	.spacer td {
		height: auto;
		padding: 0;
		border: none;
	}
	td {
		height: 40px;
		padding: 4px 8px;
		border-bottom: 1px solid var(--border-subtle);
		white-space: nowrap;
		max-width: 420px;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.check {
		width: 34px;
		padding: 0;
	}
	.check label {
		display: flex;
		align-items: center;
		min-height: 40px;
		padding-left: 14px;
		cursor: pointer;
	}
	/* The header's box marks every row shown, the whole cell its target as in the rows. */
	th.check label {
		min-height: 32px;
	}
	th.check input:is(:checked, :indeterminate) {
		opacity: 1;
	}
	th.check input:disabled {
		cursor: default;
	}
	/* The marks stay in sight, quieter until the row is pointed at, chosen or marked. */
	.check input {
		opacity: 0.45;
		margin: 0;
	}
	.check input:focus-visible {
		opacity: 1;
	}
	.more {
		width: 40px;
		padding: 2px 10px 2px 6px;
		text-align: right;
	}
	.more button {
		width: 26px;
		height: 24px;
		padding: 0;
		border: 1px solid transparent;
		border-radius: 6px;
		background: none;
		color: var(--text-muted);
		font-size: 15px;
		line-height: 1;
		opacity: 0;
	}
	tr:hover .more button,
	tr.cursor .more button,
	.more button:focus-visible {
		opacity: 1;
	}
	.more button:hover {
		border-color: var(--border);
		background: var(--surface-2);
		color: var(--text);
	}
	tr:hover .check input,
	tr.cursor .check input,
	tr.checked .check input {
		opacity: 1;
	}
	tbody tr {
		cursor: default;
	}
	tbody tr.row:hover {
		background: color-mix(in srgb, var(--surface-2) 55%, transparent);
	}
	tbody tr.checked {
		background: color-mix(in srgb, var(--accent) 7%, transparent);
	}
	tbody tr.cursor {
		background: color-mix(in srgb, var(--accent) 10%, var(--surface-1));
	}
	/* The mark and the name stay in view when the list scrolls sideways, so each row keeps its name. */
	.check,
	th.name,
	td.name {
		position: sticky;
		z-index: 1;
		background: var(--surface-1);
	}
	.check {
		left: 0;
	}
	th.name,
	td.name {
		left: var(--check-width, 34px);
	}
	th.check,
	th.name {
		z-index: 2;
	}
	tbody tr.row:hover :is(td.check, td.name) {
		background: color-mix(in srgb, var(--surface-2) 55%, var(--surface-1));
	}
	tbody tr.checked :is(td.check, td.name) {
		background: color-mix(in srgb, var(--accent) 7%, var(--surface-1));
	}
	tbody tr.cursor :is(td.check, td.name) {
		background: color-mix(in srgb, var(--accent) 10%, var(--surface-1));
	}
	tbody tr.cursor td.check {
		box-shadow: inset 3px 0 0 var(--accent);
	}
	/* The name opens the object: a faint underline says so, a full one when pointed at. */
	.open {
		max-width: 100%;
		padding: 0;
		border: none;
		background: none;
		color: var(--text);
		font: inherit;
		font-weight: 600;
		text-align: left;
		overflow: hidden;
		text-overflow: ellipsis;
		text-decoration: underline;
		text-decoration-color: color-mix(in srgb, currentColor 30%, transparent);
		text-decoration-thickness: 1px;
		text-underline-offset: 3px;
	}
	/* Room for the mark of a forwarded row, which stays in view when the name is cut short. */
	.open.forwarded {
		max-width: calc(100% - 18px);
	}
	.forward-mark {
		display: inline-flex;
		margin-left: 5px;
		vertical-align: middle;
		color: var(--ok);
	}
	.open:hover,
	.open:focus-visible {
		color: var(--accent-strong);
		text-decoration-color: currentColor;
	}
	td.name {
		font-family: var(--mono);
		font-size: 12.5px;
	}
	/* Event messages take two lines instead of one long line; the title has all of it. */
	td.wrap {
		min-width: 260px;
		max-width: 520px;
	}
	td.wrap .clamp {
		white-space: normal;
		overflow: hidden;
		display: -webkit-box;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		-webkit-box-orient: vertical;
		line-height: 1.3;
	}
	.status {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.strain {
		padding: 0 6px;
		border-radius: 999px;
		background: color-mix(in srgb, var(--bad) 14%, transparent);
		color: var(--bad);
		font-size: 11.5px;
		font-weight: 600;
		white-space: nowrap;
	}
	.muted {
		color: var(--text-muted);
	}
	/* Numbers line up on the right, with digits of one width, so they compare by size at a glance. */
	.numeric {
		font-variant-numeric: tabular-nums;
		text-align: right;
	}
	/* A metric before metrics-server answers: a quiet bar where the number will be. */
	.measuring {
		display: inline-block;
		width: 3.5ch;
		height: 0.6em;
		border-radius: 3px;
		background: color-mix(in srgb, var(--text-muted) 22%, transparent);
		vertical-align: middle;
	}
	.ok {
		color: var(--ok);
	}
	.warn {
		color: var(--warn);
	}
	.bad {
		color: var(--bad);
	}
	/* Nothing is pointed at on a touch screen: the marks and the row menu show all the time, the
	   menu button big enough for a finger. Rows are taller and their text a step bigger, by
	   TOUCH_TEXT in list-cells.ts, which fits the columns to it. */
	@media (hover: none) and (pointer: coarse) {
		table {
			font-size: 14px;
		}
		th {
			font-size: 13px;
		}
		.sort {
			padding: 13px 0;
		}
		td {
			height: 52px;
		}
		td.name {
			font-size: 14px;
		}
		.check label {
			min-height: 52px;
		}
		th.check label {
			min-height: 42px;
		}
		.check input {
			opacity: 1;
		}
		.more {
			padding: 0 2px;
		}
		.more button {
			width: 36px;
			height: 36px;
			opacity: 1;
		}
	}
</style>
