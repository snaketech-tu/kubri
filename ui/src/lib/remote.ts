/** Remote access at this computer: what the dialogs show, kept apart from them to be tested. */

import type { DeviceRights, RemoteDevice, RemoteExposure, RemoteProblem, RemoteProvider, RemoteStopped } from './api';
import { plural, t } from './i18n';

/** The provider Kubri publishes through. */
export const PROVIDER: RemoteProvider = 'tailscale';

/** How long a public address stays up without a device, as the server counts. */
export const PUBLIC_IDLE_HOURS = 8;

/** A device whose approval ends within this many days is offered another 30. */
const EXTEND_WITHIN_DAYS = 7;

const DAY = 24 * 60 * 60 * 1000;

const PROVIDER_NAMES: Record<RemoteProvider, string> = { tailscale: 'Tailscale' };

export function providerName(provider: RemoteProvider): string {
	return PROVIDER_NAMES[provider];
}

/** What keeps Kubri from being published, and what to do about it. */
export interface ProblemText {
	title: string;
	detail: string;
	/** A command to run once, shown to copy. */
	command?: string;
	/** A page that helps, with the link's text. */
	link?: { url: string; label: string };
}

export function problemText(problem: RemoteProblem, provider: RemoteProvider, help?: string): ProblemText {
	const name = providerName(provider);
	const shown = describe(problem, name);
	if (problem.problem === 'needsApproval') return { ...shown, link: { url: problem.url, label: t('Turn it on in {provider}', { provider: name }) } };
	if (help) return { ...shown, link: { url: help, label: problem.problem === 'notInstalled' ? t('Download {provider}', { provider: name }) : t('How to') } };
	return shown;
}

function describe(problem: RemoteProblem, name: string): ProblemText {
	const values = { provider: name };
	switch (problem.problem) {
		case 'notInstalled':
			return { title: t('{provider} is not installed', values), detail: t('Install {provider} on this computer and sign in, then check again.', values) };
		case 'notRunning':
			return { title: t('{provider} does not run', values), detail: t('Start {provider} on this computer, then check again.', values) };
		case 'signedOut':
			return { title: t('{provider} is signed out', values), detail: t('Sign in to {provider} on this computer, then check again.', values) };
		case 'stopped':
			return { title: t('{provider} is disconnected', values), detail: t('Connect {provider} on this computer, then check again.', values) };
		case 'noOwner':
			return {
				title: t('This computer belongs to no one in {provider}', values),
				detail: t('It is tagged, so Kubri cannot tell your devices from others. Sign it in with your own account instead.')
			};
		case 'httpsOff':
			return {
				title: t('HTTPS certificates are off in your tailnet'),
				detail: t('Without them a phone can make no passkey. Turn them on once, then check again.')
			};
		case 'publicNotAllowed':
			return {
				title: t('Funnel is not allowed for this computer'),
				detail: t('Allow Funnel for it in your tailnet’s access controls, then check again.')
			};
		case 'publicOff':
			return {
				title: t('Remote access over the internet is off'),
				detail: t('Turn it on under Settings, Experimental, then check again.')
			};
		case 'needsPermission':
			return {
				title: t('Kubri may not publish with {provider} yet', values),
				detail: t('Allow it once by running this in a terminal, then check again:'),
				command: problem.command
			};
		case 'needsApproval':
			return { title: t('{provider} asks to turn this on first', values), detail: t('Open the page, turn it on, then start again.') };
		case 'portsTaken':
			return {
				title: t('{provider} already publishes something on every port Kubri can use', values),
				detail: t('Free port 443, 8443 or 10000 in {provider}, then start again.', values)
			};
		case 'failed':
			return { title: t('{provider} did not publish Kubri', values), detail: problem.message };
	}
}

/** Why remote access went down by itself. */
export function stoppedText(stopped: RemoteStopped): string {
	switch (stopped.reason) {
		case 'providerEnded':
			return t('Remote access went down because the provider stopped: {message}', { message: stopped.message });
		case 'publicOff':
			return t('Remote access over the internet went down because it was turned off in the settings.');
		case 'idle':
			return plural(PUBLIC_IDLE_HOURS, 'Remote access went down after {n} hour without a device.', 'Remote access went down after {n} hours without a device.');
	}
}

/** What a device may do, in a few words: `Change, never production · all contexts`. */
export function rightsText(rights: DeviceRights): string {
	const access = {
		look: t('Look only'),
		change: t('Change, never production'),
		changeProduction: t('Change, production too')
	}[rights.access];
	const contexts = rights.contexts.kind === 'all' ? t('all contexts') : plural(rights.contexts.names.length, '{n} context', '{n} contexts');
	return `${access} · ${contexts}`;
}

/** How long the approval of `device` holds on, or that it ended. */
export function approvalLeft(device: Pick<RemoteDevice, 'expiresAt'>, now: number): string {
	const days = Math.ceil((device.expiresAt - now) / DAY);
	return days > 0 ? plural(days, '{n} day left', '{n} days left') : t('approval ended');
}

/** Whether to offer approving `device` for longer: it ends within a week, or has ended. */
export function extendable(device: Pick<RemoteDevice, 'expiresAt'>, now: number): boolean {
	return device.expiresAt - now < EXTEND_WITHIN_DAYS * DAY;
}

/** The time until `until` as a countdown: `1:42`. */
export function countdown(until: number, now: number): string {
	const seconds = Math.max(0, Math.ceil((until - now) / 1000));
	return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
}

/** Six digits as two groups, easier to compare: `482 913`. */
export function spacedCode(code: string): string {
	return code.length === 6 ? `${code.slice(0, 3)} ${code.slice(3)}` : code;
}

/** The host of an address: `pc.example.ts.net`. */
export function hostOf(url: string): string {
	try {
		return new URL(url).host;
	} catch {
		return url;
	}
}

/** What the user picks in the approval dialog. */
export interface RightsChoice {
	change: boolean;
	/** Only with `change`: production stays as it is. */
	protectProduction: boolean;
	/** The contexts the device sees; null for all. */
	contexts: string[] | null;
}

/** The safe start: look only, every context. */
export const LOOK_ONLY: RightsChoice = { change: false, protectProduction: true, contexts: null };

export function rightsOf(choice: RightsChoice): DeviceRights {
	return {
		access: !choice.change ? 'look' : choice.protectProduction ? 'change' : 'changeProduction',
		contexts: choice.contexts === null ? { kind: 'all' } : { kind: 'only', names: choice.contexts }
	};
}

/** The badge while Kubri is published: red when it is on the internet. */
export function exposureBadge(exposure: RemoteExposure): { text: string; danger: boolean } {
	return exposure === 'public' ? { text: t('On the internet'), danger: true } : { text: t('On'), danger: false };
}

/** The status bar's note while Kubri is published: who is connected, and whether it is on the internet. */
export function remoteChip(exposure: RemoteExposure, online: string[]): string {
	const devices =
		online.length === 1 ? t('{name} connected', { name: online[0] }) : online.length ? plural(online.length, '{n} device connected', '{n} devices connected') : null;
	if (exposure === 'public') return devices ? `${t('On the internet')} · ${devices}` : t('On the internet');
	return devices ?? t('Remote access on');
}
