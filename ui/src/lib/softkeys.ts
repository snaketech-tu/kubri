/**
 * Keys a phone's keyboard does not have, for a shell: a row of buttons above the terminal sends
 * what the key would.
 */
export type SoftKey = 'Esc' | 'Tab' | 'Ctrl+C' | 'Ctrl+D' | 'Up' | 'Down' | 'Left' | 'Right';

export const SOFT_KEYS: readonly SoftKey[] = ['Esc', 'Tab', 'Ctrl+C', 'Ctrl+D', 'Up', 'Down', 'Left', 'Right'];

const ARROWS = { Up: 'A', Down: 'B', Right: 'C', Left: 'D' } as const;

/**
 * What `key` sends to the program. Arrows depend on the mode the program set, as with a real
 * keyboard: full-screen programs such as vim and less ask for the application form.
 */
export function softKeyData(key: SoftKey, applicationCursor: boolean): string {
	switch (key) {
		case 'Esc':
			return '\x1b';
		case 'Tab':
			return '\t';
		case 'Ctrl+C':
			return '\x03';
		case 'Ctrl+D':
			return '\x04';
		case 'Up':
		case 'Down':
		case 'Left':
		case 'Right':
			return `\x1b${applicationCursor ? 'O' : '['}${ARROWS[key]}`;
	}
}
