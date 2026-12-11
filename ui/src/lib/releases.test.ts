import { beforeEach, describe, expect, it, vi } from 'vitest';
import { releaseChannel, setReleaseChannel } from './releases';

const items = new Map<string, string>();

beforeEach(() => {
	items.clear();
	vi.stubGlobal('localStorage', {
		getItem: (key: string) => items.get(key) ?? null,
		setItem: (key: string, value: string) => void items.set(key, value),
		removeItem: (key: string) => void items.delete(key)
	});
});

describe('the update channel', () => {
	it('is stable until the betas are picked', () => {
		expect(releaseChannel()).toBe('stable');
		setReleaseChannel('beta');
		expect(releaseChannel()).toBe('beta');
		setReleaseChannel('stable');
		expect(releaseChannel()).toBe('stable');
	});

	it('is stable for anything else kept', () => {
		items.set('kubri.releaseChannel', 'nightly');
		expect(releaseChannel()).toBe('stable');
	});
});
