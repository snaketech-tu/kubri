import { afterEach, describe, expect, it } from 'vitest';
import type { RemoteProblem } from './api';
import { useLanguage } from './i18n';
import {
	LOOK_ONLY,
	approvalLeft,
	countdown,
	exposureBadge,
	extendable,
	hostOf,
	problemText,
	remoteChip,
	rightsOf,
	rightsText,
	spacedCode,
	stoppedText
} from './remote';

const DAY = 24 * 60 * 60 * 1000;
const now = Date.parse('2026-12-08T10:00:00Z');

describe('remote access texts', () => {
	afterEach(() => useLanguage('en'));

	it('says what keeps Kubri from being published, and what to do', () => {
		const problems: RemoteProblem[] = [
			{ problem: 'notInstalled' },
			{ problem: 'notRunning' },
			{ problem: 'signedOut' },
			{ problem: 'stopped' },
			{ problem: 'noOwner' },
			{ problem: 'httpsOff' },
			{ problem: 'publicNotAllowed' },
			{ problem: 'publicOff' },
			{ problem: 'needsPermission', command: 'sudo tailscale set --operator=$USER' },
			{ problem: 'needsApproval', url: 'https://login.tailscale.com/f/serve?node=n1' },
			{ problem: 'portsTaken' },
			{ problem: 'failed', message: 'tailscale ended without publishing' }
		];
		for (const problem of problems) {
			const text = problemText(problem, 'tailscale');
			expect(text.title, problem.problem).not.toBe('');
			expect(text.detail, problem.problem).not.toBe('');
		}
		expect(problemText({ problem: 'notInstalled' }, 'tailscale', 'https://tailscale.com/download')).toEqual({
			title: 'Tailscale is not installed',
			detail: 'Install Tailscale on this computer and sign in, then check again.',
			link: { url: 'https://tailscale.com/download', label: 'Download Tailscale' }
		});
		expect(problemText({ problem: 'needsPermission', command: 'sudo tailscale set --operator=$USER' }, 'tailscale').command).toBe(
			'sudo tailscale set --operator=$USER'
		);
		// The page Tailscale names is the one to open, whatever the help says.
		expect(problemText({ problem: 'needsApproval', url: 'https://login.tailscale.com/f/serve?node=n1' }, 'tailscale', 'https://example.com').link).toEqual({
			url: 'https://login.tailscale.com/f/serve?node=n1',
			label: 'Turn it on in Tailscale'
		});
		expect(problemText({ problem: 'failed', message: 'it broke' }, 'tailscale').detail).toBe('it broke');
	});

	it('says why remote access went down', () => {
		expect(stoppedText({ reason: 'idle' })).toBe('Remote access went down after 8 hours without a device.');
		expect(stoppedText({ reason: 'publicOff' })).toBe('Remote access over the internet went down because it was turned off in the settings.');
		expect(stoppedText({ reason: 'providerEnded', message: 'tailscale stopped publishing' })).toBe(
			'Remote access went down because the provider stopped: tailscale stopped publishing'
		);
	});

	it('names what a device may do', () => {
		expect(rightsText({ access: 'look', contexts: { kind: 'all' } })).toBe('Look only · all contexts');
		expect(rightsText({ access: 'change', contexts: { kind: 'only', names: ['lab'] } })).toBe('Change, never production · 1 context');
		expect(rightsText({ access: 'changeProduction', contexts: { kind: 'only', names: ['lab', 'prod'] } })).toBe('Change, production too · 2 contexts');
		useLanguage('de');
		expect(rightsText({ access: 'change', contexts: { kind: 'all' } })).toBe('Ändern, nie Produktion · alle Kontexte');
	});

	it('shows the status bar note, red words for the internet first', () => {
		expect(remoteChip('private', [])).toBe('Remote access on');
		expect(remoteChip('private', ['iPhone'])).toBe('iPhone connected');
		expect(remoteChip('private', ['iPhone', 'iPad'])).toBe('2 devices connected');
		expect(remoteChip('public', [])).toBe('On the internet');
		expect(remoteChip('public', ['iPhone'])).toBe('On the internet · iPhone connected');
		expect(exposureBadge('public')).toEqual({ text: 'On the internet', danger: true });
		expect(exposureBadge('private')).toEqual({ text: 'On', danger: false });
	});
});

describe('remote access approvals', () => {
	it('starts from looking only, at every context', () => {
		expect(rightsOf(LOOK_ONLY)).toEqual({ access: 'look', contexts: { kind: 'all' } });
		// Protecting production only matters for a device that may change.
		expect(rightsOf({ ...LOOK_ONLY, protectProduction: false })).toEqual({ access: 'look', contexts: { kind: 'all' } });
		expect(rightsOf({ change: true, protectProduction: true, contexts: ['lab'] })).toEqual({
			access: 'change',
			contexts: { kind: 'only', names: ['lab'] }
		});
		expect(rightsOf({ change: true, protectProduction: false, contexts: null })).toEqual({ access: 'changeProduction', contexts: { kind: 'all' } });
	});

	it('counts the days an approval has left, and offers more near the end', () => {
		expect(approvalLeft({ expiresAt: now + 27 * DAY }, now)).toBe('27 days left');
		expect(approvalLeft({ expiresAt: now + 3 * 60 * 60 * 1000 }, now)).toBe('1 day left');
		expect(approvalLeft({ expiresAt: now - 1 }, now)).toBe('approval ended');
		expect(extendable({ expiresAt: now + 27 * DAY }, now)).toBe(false);
		expect(extendable({ expiresAt: now + 6 * DAY }, now)).toBe(true);
		expect(extendable({ expiresAt: now - DAY }, now)).toBe(true);
	});

	it('counts down, groups the code and names the host', () => {
		expect(countdown(now + 102_000, now)).toBe('1:42');
		expect(countdown(now + 1, now)).toBe('0:01');
		expect(countdown(now - 5000, now)).toBe('0:00');
		expect(spacedCode('482913')).toBe('482 913');
		expect(spacedCode('12')).toBe('12');
		expect(hostOf('https://pc.example.ts.net:8443/')).toBe('pc.example.ts.net:8443');
		expect(hostOf('not a url')).toBe('not a url');
	});
});
