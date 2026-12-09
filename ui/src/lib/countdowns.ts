/** What is left of a countdown once it is let go, at least, so that its end does not come at once. */
export const LEAST_LEFT = 1000;

/**
 * Countdowns that can be held, as messages wait while the pointer or the focus is on them.
 * `done` gets the id of each countdown that runs out.
 */
export class Countdowns {
	#done: (id: number) => void;
	/** When each running countdown ends, and its timer. */
	#running = new Map<number, { end: number; timer: ReturnType<typeof setTimeout> }>();
	/** What is left of each countdown while they are held. */
	#left = new Map<number, number>();
	#held = false;

	constructor(done: (id: number) => void) {
		this.#done = done;
	}

	/** Starts a countdown of `ms`; while held, it waits to be let go. */
	start(id: number, ms: number) {
		this.stop(id);
		if (this.#held) this.#left.set(id, ms);
		else this.#run(id, ms);
	}

	/** Forgets a countdown without calling `done`. */
	stop(id: number) {
		clearTimeout(this.#running.get(id)?.timer);
		this.#running.delete(id);
		this.#left.delete(id);
	}

	/** Holds every countdown, or lets them go on. */
	hold(held: boolean) {
		if (held === this.#held) return;
		this.#held = held;
		if (held) {
			const now = Date.now();
			for (const [id, { end, timer }] of this.#running) {
				clearTimeout(timer);
				this.#left.set(id, end - now);
			}
			this.#running.clear();
		} else {
			const left = [...this.#left];
			this.#left.clear();
			for (const [id, ms] of left) this.#run(id, Math.max(ms, LEAST_LEFT));
		}
	}

	#run(id: number, ms: number) {
		const timer = setTimeout(() => {
			this.#running.delete(id);
			this.#done(id);
		}, ms);
		this.#running.set(id, { end: Date.now() + ms, timer });
	}
}
