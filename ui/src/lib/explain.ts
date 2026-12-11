import type { ExplainClis, ExplainPrompt, ExplainProvider } from './api';
import { t } from './i18n';
import { coreText } from './i18n/errors';

/** The models Explain suggests for Anthropic, best first. The first is the default. */
export const ANTHROPIC_MODELS = ['claude-opus-5-5', 'claude-sonnet-5-5', 'claude-haiku-5-5'];
/** OpenRouter's router, which picks a model for each question, as the core's default. */
export const OPENROUTER_AUTO = 'openrouter/auto';
/** What Claude Code takes for `--model` besides full names; empty leaves its own choice. */
export const CLAUDE_CODE_MODELS = ['opus', 'sonnet', 'haiku'];

/** The tools Kubri can run on this computer, signed in on their own, in the order shown. */
export const CLI_PROVIDERS = ['claude', 'codex', 'antigravity'] as const;

/** The question Test sends: nothing from any cluster, and a short answer. */
export const TEST_QUESTION = 'This is a test from Kubri. Reply with the single word OK.';

/** How Claude Code, Codex or Antigravity stands on this computer, for its choice in the settings. */
export type CliState = { state: 'checking' | 'found' | 'missing' | 'unavailable' | 'unknown'; text: string };

/** Whether Kubri found `provider` on this computer, from what `explainClis` said, null while it asks. */
export function cliState(clis: ExplainClis | null, provider: ExplainProvider, checking: boolean): CliState {
	if (!clis) return checking ? { state: 'checking', text: t('Looking for it…') } : { state: 'unknown', text: '' };
	if (clis.reason) return { state: 'unavailable', text: t('Not available here') };
	const cli = clis.clis.find((c) => c.provider === provider);
	if (!cli?.path) return { state: 'missing', text: t('Not found on this computer') };
	return { state: 'found', text: cli.version ? t('Installed, version {version}', { version: cli.version }) : t('Found on this computer') };
}

/** The tools Kubri found on this computer, to offer while Explain is off. */
export function foundClis(clis: ExplainClis | null): ExplainProvider[] {
	if (!clis || clis.reason) return [];
	return clis.clis.filter((c) => c.path).map((c) => c.provider);
}

/** Whether the provider is a tool Kubri runs on this computer, signed in on its own. */
export function runsCommand(provider: ExplainProvider): boolean {
	return provider === 'claude' || provider === 'codex' || provider === 'antigravity';
}

/** The command Kubri runs for a provider that runs one. */
export function cliCommand(provider: ExplainProvider): string {
	return provider === 'antigravity' ? 'agy' : provider;
}

export function providerName(provider: ExplainProvider): string {
	switch (provider) {
		case 'anthropic':
			return 'Anthropic';
		case 'openai':
			return t('an OpenAI-compatible endpoint');
		case 'openrouter':
			return 'OpenRouter';
		case 'claude':
			return 'Claude Code';
		case 'codex':
			return 'Codex';
		case 'antigravity':
			return 'Antigravity';
		default:
			return t('nobody');
	}
}

/** Why a prompt cannot be sent yet, or null when it can. */
export function explainBlocker(prompt: Pick<ExplainPrompt, 'provider' | 'model' | 'hasKey' | 'blocked'>): string | null {
	if (prompt.provider === 'none') {
		return t('Explain is off. Pick a provider in the settings: until then nothing is sent anywhere.');
	}
	if (prompt.blocked) return coreText(prompt.blocked);
	// Claude Code, Codex and Antigravity use their own sign-in and, without a model, their own default.
	if (runsCommand(prompt.provider)) return null;
	if (prompt.provider === 'anthropic' && !prompt.hasKey)
		return t('Add your Anthropic API key in the settings to send this.');
	if (prompt.provider === 'openrouter' && !prompt.hasKey)
		return t('Add your OpenRouter API key in the settings to send this.');
	if (!prompt.model) return t('Name the model to ask in the settings to send this.');
	return null;
}

/** The text of the selection inside `within`, or null when nothing there is selected. */
export function selectedText(within: HTMLElement | undefined): string | null {
	const selection = window.getSelection();
	if (!within || !selection || selection.isCollapsed || !selection.rangeCount) return null;
	const range = selection.getRangeAt(0);
	if (!within.contains(range.commonAncestorContainer)) return null;
	const text = selection.toString().trim();
	return text || null;
}
