import { describe, expect, it, vi } from 'vitest';
import { guessedName, hiddenSize, pairingToken } from './device';

const TOKEN = 'jHF9YNfzVfwVV58x3tXgjV4qUVzKdT82SpoRN36CdOc';

function page(hash: string) {
	const history = { state: { kubri: 1 }, replaceState: vi.fn() };
	return { location: { hash, pathname: '/', search: '' }, history };
}

describe('a remote device', () => {
	it('takes the pairing token out of the address', () => {
		const { location, history } = page(`#pair=${TOKEN}`);
		expect(pairingToken(location, history)).toBe(TOKEN);
		expect(history.replaceState).toHaveBeenCalledWith({ kubri: 1 }, '', '/');
	});

	it('leaves other addresses alone and drops a token that is not one', () => {
		const other = page('#/pods/default');
		expect(pairingToken(other.location, other.history)).toBeNull();
		expect(other.history.replaceState).not.toHaveBeenCalled();
		const bad = page('#pair=<script>');
		expect(pairingToken(bad.location, bad.history)).toBeNull();
		expect(bad.history.replaceState).toHaveBeenCalled();
	});

	it('starts with a name for the device', () => {
		expect(guessedName('Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X)')).toBe('iPhone');
		expect(guessedName('Mozilla/5.0 (iPad; CPU OS 18_0 like Mac OS X)')).toBe('iPad');
		expect(guessedName('Mozilla/5.0 (Linux; Android 15; Pixel 9) Mobile Safari')).toBe('Android phone');
		expect(guessedName('Mozilla/5.0 (Linux; Android 15; Tab) Safari')).toBe('Android tablet');
		expect(guessedName('curl/8')).toBe('My device');
	});

	it('knows a Secret value hidden from it', () => {
		expect(hiddenSize('<hidden, 12 bytes>')).toBe(12);
		expect(hiddenSize('<hidden, 1 byte>')).toBe(1);
		expect(hiddenSize('<hidden>')).toBe(0);
		expect(hiddenSize('aGlkZGVu')).toBeNull();
		expect(hiddenSize('<hidden, many bytes>')).toBeNull();
	});
});
