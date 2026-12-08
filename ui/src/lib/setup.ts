/**
 * The setup that opens the first time Kubri starts: its steps, and where it stands. It is kept in
 * the browser, so a change of language, which starts the UI again, goes on at the same step.
 */
import { agentId } from './agents';
import type { NamedAgent } from './api';
import { t } from './i18n';
import { store, stored } from './storage';

const KEY = 'kubri.setup';
const TOUR_KEY = 'kubri.tour';

export type SetupStep = 'welcome' | 'clusters' | 'agents' | 'watch' | 'safety' | 'done';

export const SETUP_STEPS: readonly SetupStep[] = ['welcome', 'clusters', 'agents', 'watch', 'safety', 'done'];

/** The name of each step, as the list beside it shows. */
export function stepName(step: SetupStep): string {
	switch (step) {
		case 'welcome':
			return t('Welcome');
		case 'clusters':
			return t('Clusters');
		case 'agents':
			return t('AI agents');
		case 'watch':
			return t('Monitoring');
		case 'safety':
			return t('Safety');
		case 'done':
			return t('Done');
	}
}

/**
 * The step to open at when Kubri starts: where the setup stopped for a change of language, the
 * first one the first time Kubri starts, and null otherwise. Someone who took the quick tour of an
 * earlier version has started before.
 */
export function startingStep(): number | null {
	const kept = stored(KEY);
	const at = kept?.match(/^step:(\d+)$/);
	if (at) return Math.min(Number(at[1]), SETUP_STEPS.length - 1);
	if (kept !== null || stored(TOUR_KEY) === 'seen') return null;
	return 0;
}

/** Remembers that the setup is at `step`, to go on there after the UI starts again. */
export function keepStep(step: number) {
	store(KEY, `step:${step}`);
}

/** The setup was finished or skipped: it does not open by itself again. */
export function setupDone() {
	store(KEY, 'done');
}

/** The named agent that an app acts as: the one its entry names, else the one with its name. */
export function agentOf(named: readonly NamedAgent[], app: { name: string; agent: string | null }): NamedAgent | null {
	return (
		named.find((a) => a.id === app.agent) ??
		named.find((a) => a.name.toLowerCase() === app.name.toLowerCase()) ??
		null
	);
}

/** The agents with `agent` in them: replaced where it was, else added at the end. */
export function withAgent(named: readonly NamedAgent[], agent: NamedAgent): NamedAgent[] {
	return named.some((a) => a.id === agent.id) ? named.map((a) => (a.id === agent.id ? agent : a)) : [...named, agent];
}

/** The agent for an app with the rights chosen for it, made new when there is none yet. */
export function agentFor(
	named: readonly NamedAgent[],
	app: { name: string; agent: string | null },
	rights: { mayChange: boolean; secrets: boolean }
): NamedAgent {
	const known = agentOf(named, app);
	const id =
		known?.id ??
		agentId(
			app.name,
			named.map((a) => a.id)
		);
	return { id, name: known?.name ?? app.name, ...rights };
}

/**
 * The contexts whose names say they may be production, such as `prod-eu`, to suggest marking.
 * Only a suggestion: Kubri marks nothing as production by itself.
 */
export function productionByName(names: readonly string[]): string[] {
	return names.filter((name) => /(^|[^a-z])(prod|production|prd)([^a-z]|$)/i.test(name));
}
