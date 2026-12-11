import { backend, type Channel, type UpdateCheck } from '../api';
import { dismissRelease, dismissedRelease, releaseChannel, releaseChecks, setReleaseChannel, setReleaseChecks } from '../releases';
import type { AppState } from '../state.svelte';

/** New releases of Kubri, which it asks GitHub for when it starts. */
export class Releases {
	/** Whether Kubri asks for new releases when it starts. */
	checks = $state(releaseChecks());
	/** Stable, or beta for the betas before each release too. */
	channel = $state<Channel>(releaseChannel());
	/** A release newer than this one, until the user waves it away. */
	latest = $state<UpdateCheck | null>(null);
	#app: AppState;

	constructor(app: AppState) {
		this.#app = app;
	}

	setChecks(on: boolean) {
		this.checks = on;
		setReleaseChecks(on);
		if (on) void this.check();
		else this.latest = null;
	}

	setChannel(channel: Channel) {
		this.channel = channel;
		setReleaseChannel(channel);
		this.latest = null;
		void this.check();
	}

	/** With `offer`, as when Kubri starts, opens the update dialog if Kubri can install the release. */
	async check(offer = false) {
		if (!this.checks) return;
		try {
			const channel = this.channel;
			const latest = await backend.checkUpdate(channel);
			// The channel changed while GitHub answered: that check has the answer.
			if (channel !== this.channel) return;
			this.latest = latest.newer && latest.version !== dismissedRelease() ? latest : null;
			if (offer && this.latest?.installable) this.#app.updateOpen = true;
		} catch {
			// Offline or rate-limited: no notice, and the next start asks again.
		}
	}

	/** Hides the release until the next one. */
	dismiss() {
		if (this.latest) dismissRelease(this.latest.version);
		this.latest = null;
		this.#app.updateOpen = false;
	}
}
