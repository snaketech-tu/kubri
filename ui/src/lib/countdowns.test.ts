import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Countdowns, LEAST_LEFT } from './countdowns';

describe('Countdowns', () => {
	beforeEach(() => {
		vi.useFakeTimers();
	});
	afterEach(() => {
		vi.useRealTimers();
	});

	it('calls done when a countdown runs out', () => {
		const done: number[] = [];
		const countdowns = new Countdowns((id) => done.push(id));
		countdowns.start(1, 4000);
		countdowns.start(2, 8000);
		vi.advanceTimersByTime(4000);
		expect(done).toEqual([1]);
		vi.advanceTimersByTime(4000);
		expect(done).toEqual([1, 2]);
	});

	it('forgets a stopped countdown', () => {
		const done: number[] = [];
		const countdowns = new Countdowns((id) => done.push(id));
		countdowns.start(1, 4000);
		countdowns.stop(1);
		vi.advanceTimersByTime(10_000);
		expect(done).toEqual([]);
	});

	it('waits while held and goes on with what was left', () => {
		const done: number[] = [];
		const countdowns = new Countdowns((id) => done.push(id));
		countdowns.start(1, 4000);
		vi.advanceTimersByTime(1500);
		countdowns.hold(true);
		vi.advanceTimersByTime(60_000);
		expect(done).toEqual([]);
		countdowns.hold(false);
		vi.advanceTimersByTime(2499);
		expect(done).toEqual([]);
		vi.advanceTimersByTime(1);
		expect(done).toEqual([1]);
	});

	it('starts a countdown begun while held only once let go', () => {
		const done: number[] = [];
		const countdowns = new Countdowns((id) => done.push(id));
		countdowns.hold(true);
		countdowns.start(1, 4000);
		vi.advanceTimersByTime(10_000);
		expect(done).toEqual([]);
		countdowns.hold(false);
		vi.advanceTimersByTime(4000);
		expect(done).toEqual([1]);
	});

	it('leaves at least a moment after letting go', () => {
		const done: number[] = [];
		const countdowns = new Countdowns((id) => done.push(id));
		countdowns.start(1, 4000);
		vi.advanceTimersByTime(3990);
		countdowns.hold(true);
		countdowns.hold(false);
		vi.advanceTimersByTime(LEAST_LEFT - 1);
		expect(done).toEqual([]);
		vi.advanceTimersByTime(1);
		expect(done).toEqual([1]);
	});
});
