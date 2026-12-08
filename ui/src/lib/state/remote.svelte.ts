import { backend, type Approval, type RemoteAccessState, type RemoteApi, type RemoteBlocked, type RemoteExposure, type RemoteReadiness } from '../api';
import { errorMessage } from '../format';
import { t } from '../i18n';
import { PROVIDER, stoppedText } from '../remote';
import type { AppState } from '../state.svelte';

/** How often the dialogs ask for news while remote access is on or its dialog open. */
const POLL_MS = 1000;

/** Remote access from the user's other devices, such as a phone; only in the desktop app. */
export class RemoteAccess {
	/** The remote access dialog. */
	open = $state(false);
	state = $state<RemoteAccessState | null>(null);
	#app: AppState;
	#api: RemoteApi | undefined = backend.remote;

	constructor(app: AppState) {
		this.#app = app;
	}

	/** Whether this app can be reached from other devices at all. */
	get available(): boolean {
		return !!this.#api;
	}

	/** Whether the user turned on publishing Kubri on the internet, under the experimental settings. */
	get publicAllowed(): boolean {
		return this.#app.prefs.settings.experimental.publicRemoteAccess;
	}

	/** Turns publishing on the internet on or off; turned off, a public address goes down at once. */
	async allowPublic(allowed: boolean) {
		const saved = await this.#app.prefs.setExperimentalSettings({ ...this.#app.prefs.settings.experimental, publicRemoteAccess: allowed });
		if (saved && !allowed && this.published?.exposure === 'public') await this.stop();
	}

	get published() {
		return this.state?.published ?? null;
	}

	/** The devices signed in now. */
	get online() {
		return this.state?.status.devices.filter((d) => d.online) ?? [];
	}

	/** Whether to keep asking for news: something can change without the user doing anything. */
	get watching(): boolean {
		return this.open || !!this.published;
	}

	async refresh() {
		if (!this.#api) return;
		try {
			const next = await this.#api.state();
			const before = this.state;
			// Most news is no news: what shows it is left as it is.
			if (JSON.stringify(next) === JSON.stringify(before)) return;
			this.state = next;
			if (before?.published && !next.published && next.stopped) this.#app.toast(stoppedText(next.stopped), 'bad');
		} catch {
			// The next poll asks again.
		}
	}

	/** Asks for news every second while [`watching`]; returns a function that stops. */
	follow(): () => void {
		void this.refresh();
		const timer = setInterval(() => void this.refresh(), POLL_MS);
		return () => clearInterval(timer);
	}

	async check(exposure: RemoteExposure): Promise<RemoteReadiness> {
		if (!this.#api) return { kind: 'blocked', blocked: failed(t('Remote access is only in the desktop app')) };
		try {
			return await this.#api.check(PROVIDER, exposure);
		} catch (err) {
			return { kind: 'blocked', blocked: failed(errorMessage(err)) };
		}
	}

	/** Publishes Kubri; what keeps it from being published, or null. */
	async start(exposure: RemoteExposure): Promise<RemoteBlocked | null> {
		if (!this.#api) return failed(t('Remote access is only in the desktop app'));
		let blocked: RemoteBlocked | null;
		try {
			blocked = await this.#api.start(PROVIDER, exposure);
		} catch (err) {
			blocked = failed(errorMessage(err));
		}
		// Right after starting, the dialog shows a QR code at once.
		if (!blocked) {
			try {
				await this.#api.offer();
			} catch {
				// The dialog offers a new code.
			}
		}
		await this.refresh();
		return blocked;
	}

	async stop() {
		await this.#api?.stop();
		await this.refresh();
		this.#app.toast(t('Remote access is off. Devices are signed out.'));
	}

	async offer() {
		await this.#api?.offer();
		await this.refresh();
	}

	async answer(id: string, approval: Approval | null) {
		await this.#api?.answer(id, approval);
		await this.refresh();
		this.#app.toast(approval ? t('Added {name}', { name: approval.name.trim() }) : t('Turned the device away'));
	}

	async remove(id: string) {
		await this.#api?.remove(id);
		await this.refresh();
	}

	async extend(id: string) {
		await this.#api?.extend(id);
		await this.refresh();
	}

	async activity() {
		return (await this.#api?.activity()) ?? [];
	}
}

function failed(message: string): RemoteBlocked {
	return { provider: PROVIDER, problem: { problem: 'failed', message } };
}
