import type { Channel } from './api';
import { store, stored } from './storage';

/** Whether Kubri asks GitHub for new releases, for which channel, and which one the user waved away. */
const CHECKS = 'kubri.releaseChecks';
const CHANNEL = 'kubri.releaseChannel';
const DISMISSED = 'kubri.releaseDismissed';

/** On unless turned off. */
export const releaseChecks = () => stored(CHECKS) !== 'off';
export const setReleaseChecks = (on: boolean) => store(CHECKS, on ? 'on' : 'off');
/** Stable unless the user picked the betas too. */
export const releaseChannel = (): Channel => (stored(CHANNEL) === 'beta' ? 'beta' : 'stable');
export const setReleaseChannel = (channel: Channel) => store(CHANNEL, channel);
export const dismissedRelease = () => stored(DISMISSED);
export const dismissRelease = (version: string) => store(DISMISSED, version);
