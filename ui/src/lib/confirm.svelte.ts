import { confirmHeader, usePasskey, type RequestOptionsJson } from './api/webauthn';
import { t } from './i18n';

/** A request of a remote device that waits for the user to confirm it with the passkey. */
interface Waiting {
	/** What the user confirms, in a few words. */
	what: string;
	options: RequestOptionsJson;
	resolve: (header: string) => void;
	reject: (err: Error) => void;
}

/**
 * On a remote device, every change of a cluster, every shell and showing the values of Secrets
 * is confirmed with the device's passkey. The server answers such a request with 428 and what
 * the passkey has to sign; the sheet asks the user, since a passkey needs a tap of its own, and
 * the request goes again with the signed answer.
 */
class Confirmation {
	waiting = $state<Waiting | null>(null);

	/** Asks the user to confirm `what`; answers the `Kubri-Confirm` header, or fails when they do not. */
	ask(what: string, options: RequestOptionsJson): Promise<string> {
		this.waiting?.reject(new Error(t('Not confirmed with your passkey')));
		return new Promise((resolve, reject) => (this.waiting = { what, options, resolve, reject }));
	}

	/** The user tapped Confirm: the passkey signs, Face ID or a fingerprint first. */
	async confirm() {
		const waiting = this.waiting;
		if (!waiting) return;
		const credential = await usePasskey(waiting.options);
		if (this.waiting !== waiting) return;
		this.waiting = null;
		waiting.resolve(confirmHeader(credential));
	}

	cancel() {
		const waiting = this.waiting;
		this.waiting = null;
		waiting?.reject(new Error(t('Not confirmed with your passkey')));
	}
}

export const confirmation = new Confirmation();

/**
 * `fetch`, and once more with the passkey's confirmation when the server asks for one. The
 * body goes again exactly as before, since the passkey signs a hash of it.
 */
export async function fetchConfirmed(url: string, init: RequestInit & { body?: string }, what: string): Promise<Response> {
	const response = await fetch(url, init);
	if (response.status !== 428) return response;
	const payload = (await response.json().catch(() => null)) as { error?: string; confirm?: RequestOptionsJson } | null;
	if (!payload?.confirm) throw new Error(payload?.error ?? `${response.status} ${response.statusText}`);
	const header = await confirmation.ask(what, payload.confirm);
	return fetch(url, { ...init, headers: { ...(init.headers as Record<string, string> | undefined), 'kubri-confirm': header } });
}
