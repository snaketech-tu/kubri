/**
 * A remote device, such as a phone, using the Kubri on the user's computer: pairing it, and
 * what it shows differently, since it reaches the clusters but not the computer.
 */
import { t } from './i18n';

/** A pairing token as the computer makes them: 32 random bytes in base64url. */
const TOKEN = /^[A-Za-z0-9_-]{16,128}$/;

/**
 * The one-time token of the QR code the page was opened with (`#pair=…`). It is taken out of
 * the address at once, so that neither a reload nor the browser's history keeps it.
 */
export function pairingToken(location: Pick<Location, 'hash' | 'pathname' | 'search'>, history: Pick<History, 'state' | 'replaceState'>): string | null {
	const match = /^#pair=(.*)$/.exec(location.hash);
	if (!match) return null;
	history.replaceState(history.state, '', `${location.pathname}${location.search}`);
	return TOKEN.test(match[1]) ? match[1] : null;
}

/** A name for this device to start the pairing with, which the user can change. */
export function guessedName(userAgent: string): string {
	if (/iPhone/.test(userAgent)) return 'iPhone';
	if (/iPad/.test(userAgent)) return 'iPad';
	if (/Android/.test(userAgent)) return /Mobile/.test(userAgent) ? t('Android phone') : t('Android tablet');
	if (/Macintosh/.test(userAgent)) return 'Mac';
	if (/Windows/.test(userAgent)) return t('Windows PC');
	return t('My device');
}

/** How a Secret's value looks while hidden from a device: `<hidden, 12 bytes>`, or `<hidden>`. */
const HIDDEN = /^<hidden(?:, (\d+) bytes?)?>$/;

/** The size of a Secret's value hidden from this device, or null when the value is there. */
export function hiddenSize(value: string): number | null {
	const match = HIDDEN.exec(value);
	if (!match) return null;
	return match[1] ? Number(match[1]) : 0;
}
