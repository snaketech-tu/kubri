/**
 * Passkeys on a remote device: Kubri sends the options for `navigator.credentials` as JSON,
 * with binary values in base64url, and takes the answer back the same way. Browsers that
 * already read and write that JSON themselves do not all exist yet, so this does it by hand.
 */

/** A passkey's options as Kubri sends them: `challenge` and IDs in base64url. */
export interface CreationOptionsJson {
	challenge: string;
	rp: { id: string; name: string };
	user: { id: string; name: string; displayName: string };
	pubKeyCredParams: { type: 'public-key'; alg: number }[];
	timeout?: number;
	attestation?: AttestationConveyancePreference;
	authenticatorSelection?: AuthenticatorSelectionCriteria;
	excludeCredentials?: { type: 'public-key'; id: string }[];
}

export interface RequestOptionsJson {
	challenge: string;
	rpId: string;
	timeout?: number;
	userVerification?: UserVerificationRequirement;
	allowCredentials?: { type: 'public-key'; id: string }[];
}

/** A passkey's answer as Kubri reads it, like `PublicKeyCredential.toJSON()` writes it. */
export interface CredentialJson {
	id: string;
	rawId: string;
	type: string;
	response: {
		clientDataJSON: string;
		attestationObject?: string;
		authenticatorData?: string;
		signature?: string;
		userHandle?: string;
	};
}

export function toBase64url(bytes: ArrayBuffer | Uint8Array): string {
	const view = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
	let text = '';
	for (const byte of view) text += String.fromCharCode(byte);
	return btoa(text).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

export function fromBase64url(text: string): Uint8Array<ArrayBuffer> {
	const base64 = text.replace(/-/g, '+').replace(/_/g, '/');
	const raw = atob(base64 + '='.repeat((4 - (base64.length % 4)) % 4));
	return Uint8Array.from(raw, (c) => c.charCodeAt(0));
}

function descriptors(list: { type: 'public-key'; id: string }[] | undefined): PublicKeyCredentialDescriptor[] | undefined {
	return list?.map((d) => ({ type: d.type, id: fromBase64url(d.id) }));
}

export function creationOptions(json: CreationOptionsJson): PublicKeyCredentialCreationOptions {
	return {
		...json,
		challenge: fromBase64url(json.challenge),
		user: { ...json.user, id: fromBase64url(json.user.id) },
		excludeCredentials: descriptors(json.excludeCredentials)
	};
}

export function requestOptions(json: RequestOptionsJson): PublicKeyCredentialRequestOptions {
	return { ...json, challenge: fromBase64url(json.challenge), allowCredentials: descriptors(json.allowCredentials) };
}

/** The parts of a passkey's answer Kubri reads, from a browser's `PublicKeyCredential`. */
interface Answer {
	id: string;
	rawId: ArrayBuffer;
	type: string;
	response: {
		clientDataJSON: ArrayBuffer;
		attestationObject?: ArrayBuffer;
		authenticatorData?: ArrayBuffer;
		signature?: ArrayBuffer;
		userHandle?: ArrayBuffer | null;
	};
}

export function credentialJson(answer: Answer): CredentialJson {
	const r = answer.response;
	const optional = (bytes: ArrayBuffer | null | undefined) => (bytes ? toBase64url(bytes) : undefined);
	return {
		id: answer.id,
		rawId: toBase64url(answer.rawId),
		type: answer.type,
		response: {
			clientDataJSON: toBase64url(r.clientDataJSON),
			attestationObject: optional(r.attestationObject),
			authenticatorData: optional(r.authenticatorData),
			signature: optional(r.signature),
			userHandle: optional(r.userHandle)
		}
	};
}

/** Whether this browser makes passkeys here: it needs HTTPS, which Kubri's address has. */
export function passkeysWork(): boolean {
	return typeof window !== 'undefined' && window.isSecureContext && typeof window.PublicKeyCredential === 'function';
}

/** Makes a passkey on this device: Face ID, a fingerprint or the device's PIN. */
export async function createPasskey(options: CreationOptionsJson): Promise<CredentialJson> {
	const made = await navigator.credentials.create({ publicKey: creationOptions(options) });
	if (!made) throw new Error('no passkey was made');
	return credentialJson(made as unknown as Answer);
}

/** Signs `options` with a passkey of this device. */
export async function usePasskey(options: RequestOptionsJson): Promise<CredentialJson> {
	const used = await navigator.credentials.get({ publicKey: requestOptions(options) });
	if (!used) throw new Error('no passkey answered');
	return credentialJson(used as unknown as Answer);
}

/** The `Kubri-Confirm` header for a request the passkey confirmed. */
export function confirmHeader(credential: CredentialJson): string {
	return toBase64url(new TextEncoder().encode(JSON.stringify(credential)));
}
