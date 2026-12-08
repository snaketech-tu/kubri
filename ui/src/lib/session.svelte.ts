import { isTauri } from '@tauri-apps/api/core';
import type { DeviceSession } from './api/generated/DeviceSession';
import type { RemoteExposure } from './api/generated/RemoteExposure';
import { pairingToken } from './device';
import { t } from './i18n';

/** Someone signed in to a Kubri shared by a team, as the clusters know them. */
export interface Person {
	name: string;
	groups: string[];
}

/** How people sign in: a password or OpenID Connect on kubri-server, a passkey on a remote device. */
type Method = 'password' | 'oidc' | 'device';

/** Whether kubri-server asks people to sign in and how, and whether this browser has. */
interface SessionState {
	required: boolean;
	signedIn: boolean;
	method?: Method;
	/** The OpenID Connect provider's name, for the sign-in button. */
	provider?: string;
	person?: Person;
	/** On a remote device: how far the computer published Kubri, and the device's session. */
	exposure?: RemoteExposure | null;
	device?: DeviceSession | null;
}

async function post(path: string, body?: unknown) {
	const response = await fetch(`/api${path}`, {
		method: 'POST',
		headers: body === undefined ? undefined : { 'content-type': 'application/json' },
		body: body === undefined ? undefined : JSON.stringify(body)
	});
	if (!response.ok) {
		const payload = await response.json().catch(() => null);
		throw new Error(payload?.error ?? `${response.status} ${response.statusText}`);
	}
}

/**
 * When a remote device's session ends, the page starts over: nothing it showed of the clusters
 * stays in memory, and signing in again does not reopen a shell that was open before.
 */
function startOver() {
	location.reload();
}

/** Signing in to kubri-server. The desktop app has nothing to sign in to. */
class Session {
	checked = $state(isTauri());
	required = $state(false);
	signedIn = $state(true);
	method = $state<Method | null>(null);
	provider = $state<string | null>(null);
	/** Who signed in, on a Kubri shared by a team. */
	person = $state<Person | null>(null);
	/** On a remote device, such as a phone, using the Kubri on the user's computer: its session. */
	device = $state<DeviceSession | null>(null);
	/** Whether the computer published Kubri on the internet, or only to the user's devices. */
	exposure = $state<RemoteExposure | null>(null);
	/** The one-time pairing token from the QR code the device was opened with. */
	pairing = $state<string | null>(null);

	/** Whether this is a remote device: it reaches only the clusters, not the computer. */
	get remote(): boolean {
		return this.method === 'device';
	}

	async check() {
		if (isTauri()) return;
		try {
			const response = await fetch('/api/session');
			if (response.ok) {
				const state: SessionState = await response.json();
				this.required = state.required;
				this.signedIn = state.signedIn;
				this.method = state.method ?? null;
				this.provider = state.provider ?? null;
				this.person = state.person ?? null;
				this.device = state.device ?? null;
				this.exposure = state.exposure ?? null;
				if (state.method === 'device') this.pairing ??= pairingToken(location, history);
			}
		} catch {
			// The app shows that the server cannot be reached.
		}
		this.checked = true;
	}

	async signIn(password: string) {
		try {
			await post('/login', { password });
		} catch (err) {
			throw err instanceof TypeError ? new Error(t('Could not reach kubri-server')) : err;
		}
		this.signedIn = true;
	}

	async signOut() {
		await post('/logout').catch(() => {});
		if (this.remote) {
			startOver();
			return;
		}
		this.signedIn = false;
		this.person = null;
		this.device = null;
	}

	#rechecking: Promise<void> | null = null;

	/**
	 * The server turned a request away: the session ended, or the server restarted. Asks the
	 * server instead of assuming it, once for a burst of failed requests.
	 */
	expired() {
		if (!this.signedIn) return;
		this.#rechecking ??= this.check().finally(() => {
			this.#rechecking = null;
			if (this.remote && !this.signedIn) startOver();
		});
	}
}

export const session = new Session();
