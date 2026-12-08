import { describe, expect, it } from 'vitest';
import { confirmHeader, creationOptions, credentialJson, fromBase64url, requestOptions, toBase64url } from './webauthn';

const bytes = (...values: number[]) => new Uint8Array(values).buffer;

describe('passkeys on a remote device', () => {
	it('writes and reads base64url without padding', () => {
		const all = Uint8Array.from({ length: 256 }, (_, i) => i);
		const text = toBase64url(all);
		expect(text).not.toMatch(/[+/=]/);
		expect([...fromBase64url(text)]).toEqual([...all]);
		for (const length of [0, 1, 2, 3, 4]) {
			const some = all.slice(250 - length, 250);
			expect([...fromBase64url(toBase64url(some))]).toEqual([...some]);
		}
		expect(toBase64url(bytes(0xfb, 0xff))).toBe('-_8');
	});

	it('turns the options Kubri sends into what the browser takes', () => {
		const created = creationOptions({
			challenge: 'AQID',
			rp: { id: 'pc.example.ts.net', name: 'Kubri' },
			user: { id: 'BAU', name: 'Kubri pc', displayName: 'Kubri pc' },
			pubKeyCredParams: [{ type: 'public-key', alg: -7 }]
		});
		expect([...new Uint8Array(created.challenge as ArrayBuffer)]).toEqual([1, 2, 3]);
		expect([...new Uint8Array(created.user.id as ArrayBuffer)]).toEqual([4, 5]);
		expect(created.rp.id).toBe('pc.example.ts.net');

		const asked = requestOptions({ challenge: 'AQID', rpId: 'pc.example.ts.net', allowCredentials: [{ type: 'public-key', id: 'BgcI' }] });
		expect([...new Uint8Array(asked.allowCredentials?.[0].id as ArrayBuffer)]).toEqual([6, 7, 8]);
		expect(requestOptions({ challenge: 'AQID', rpId: 'x' }).allowCredentials).toBeUndefined();
	});

	it('sends the answer back as Kubri reads it, and as the header of a confirmation', () => {
		const json = credentialJson({
			id: 'CQo',
			rawId: bytes(9, 10),
			type: 'public-key',
			response: { clientDataJSON: bytes(1), authenticatorData: bytes(2), signature: bytes(3), userHandle: null }
		});
		expect(json).toEqual({
			id: 'CQo',
			rawId: 'CQo',
			type: 'public-key',
			response: { clientDataJSON: 'AQ', attestationObject: undefined, authenticatorData: 'Ag', signature: 'Aw', userHandle: undefined }
		});
		const header = confirmHeader(json);
		expect(JSON.parse(new TextDecoder().decode(fromBase64url(header)))).toEqual(JSON.parse(JSON.stringify(json)));
	});
});
