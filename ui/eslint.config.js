// Lint rules for the UI. Every rule is an error: CI fails on any finding, and a disable comment
// that no longer silences anything fails too. They keep code typed (no `any`, every case of a
// union handled, no forgotten promises) and small (short, flat functions with few parameters).
import js from '@eslint/js';
import svelte from 'eslint-plugin-svelte';
import globals from 'globals';
import ts from 'typescript-eslint';

export default ts.config(
	{ ignores: ['build/', '.svelte-kit/', 'src-tauri/', 'src/lib/api/generated/'] },
	js.configs.recommended,
	ts.configs.strictTypeChecked,
	svelte.configs.recommended,
	{
		linterOptions: { reportUnusedDisableDirectives: 'error' },
		languageOptions: {
			globals: globals.browser,
			parserOptions: {
				projectService: { allowDefaultProject: ['eslint.config.js'] },
				extraFileExtensions: ['.svelte']
			}
		}
	},
	{
		files: ['**/*.svelte', '**/*.svelte.ts'],
		languageOptions: { parserOptions: { parser: ts.parser } }
	},
	{
		rules: {
			'@typescript-eslint/switch-exhaustiveness-check': 'error',
			// `onclick={() => go()}` is how Svelte handlers read; a value from it is never used.
			'@typescript-eslint/no-confusing-void-expression': ['error', { ignoreArrowShorthand: true }],
			// `void x;` is how an effect reads a value only to rerun when it changes.
			'@typescript-eslint/no-meaningless-void-operator': 'off',
			'@typescript-eslint/restrict-template-expressions': ['error', { allowNumber: true }],
			complexity: ['error', 15],
			'max-depth': ['error', 4],
			'max-params': ['error', 4]
		}
	}
);
