/**
 * What a remote device, such as a phone, asks the Kubri on the user's computer beyond the
 * calls every app makes: pairing, signing in with its passkey, showing the values of Secrets
 * and opening shells. Changes are confirmed with the passkey (`fetchConfirmed`).
 */
import { fetchConfirmed } from '../confirm.svelte';
import { t } from '../i18n';
import { session } from '../session.svelte';
import type { DeviceSession } from './generated/DeviceSession';
import type { CreationOptionsJson, CredentialJson, RequestOptionsJson } from './webauthn';

export type { DeviceSession };

/** Where a device that asked to be added stands. */
export type PairingProgress =
	| { state: 'waiting' }
	| { state: 'denied' }
	| { state: 'expired' }
	| { state: 'approved'; options: CreationOptionsJson };

async function answer<T>(response: Response): Promise<T> {
	if (response.status === 401) session.expired();
	if (!response.ok) {
		const payload = (await response.json().catch(() => null)) as { error?: string } | null;
		throw new Error(payload?.error ?? `${response.status} ${response.statusText}`);
	}
	return (await response.json()) as T;
}

function post(path: string, body: unknown, what = t('Confirm this change')): Promise<Response> {
	return fetchConfirmed(`/api${path}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) }, what);
}

/** Asks to add this device under `name`; the computer shows the same six digits. */
export async function askToPair(token: string, name: string): Promise<{ id: string; code: string }> {
	return answer(await post('/remote/pair', { token, name }));
}

export async function pairingProgress(id: string): Promise<PairingProgress> {
	return answer(await fetch(`/api/remote/pair/${encodeURIComponent(id)}`));
}

/** Adds this device with the passkey it made once approved, and signs it in. */
export async function addDevice(id: string, credential: CredentialJson): Promise<void> {
	await answer(await post('/remote/register', { id, credential }));
}

/** What the passkey signs to sign in. */
export async function signInOptions(): Promise<RequestOptionsJson> {
	return answer(await post('/remote/challenge', {}));
}

export async function signIn(credential: CredentialJson): Promise<void> {
	await answer(await post('/remote/sign-in', { credential }));
}

/** Shows this device the values of Secrets for 5 minutes, once the passkey confirmed it, or hides them. */
export async function showSecrets(show: boolean): Promise<DeviceSession> {
	const device = await answer<DeviceSession>(await post('/remote/secrets', { show }, t('Show the values of Secrets for 5 minutes')));
	session.device = device;
	return device;
}

/** Confirms a shell with the passkey; its socket opens it with the ticket. */
export async function shellTicket(request: unknown): Promise<string> {
	const reply = await answer<{ ticket: string }>(await post('/remote/terminal', request, t('Open a shell')));
	return reply.ticket;
}
