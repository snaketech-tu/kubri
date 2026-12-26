// Fails when a source file is too long, so files get split before they grow out of hand.
//
//   node scripts/check-file-sizes.cjs
const { execFileSync } = require('node:child_process');
const fs = require('node:fs');
const path = require('node:path');

const LIMIT = 1000;

// Files older than the limit, with the lines each may have. The numbers may only go down: when
// you split a file, lower its number, or remove it once the file is within the limit.
const LONGER = {
	'crates/kubri-core/src/device.rs': 1250,
	'crates/kubri-core/src/explain.rs': 1250,
	'crates/kubri-core/src/graph.rs': 1150,
	'crates/kubri-core/src/helm.rs': 1300,
	'crates/kubri-core/src/history.rs': 1450,
	'crates/kubri-core/src/kubeconfig.rs': 1350,
	'crates/kubri-core/src/logs.rs': 1050,
	'crates/kubri-core/src/plugin.rs': 1100,
	'crates/kubri-core/src/portforward.rs': 1600,
	'crates/kubri-core/src/pulse.rs': 1300,
	'crates/kubri-core/src/sanitizer.rs': 1700,
	'crates/kubri-core/src/settings.rs': 1300,
	'crates/kubri-core/src/snapshot.rs': 1500,
	'crates/kubri-core/src/tests.rs': 1600,
	'crates/kubri-mcp/src/tools.rs': 1250,
	'crates/kubri-server/src/oidc.rs': 1050,
	'ui/src/lib/components/AddFavoritesDialog.svelte': 1100,
	'ui/src/lib/components/ConfigView.svelte': 1200,
	'ui/src/lib/components/DetailsPanel.svelte': 1250,
	'ui/src/lib/components/HelmView.svelte': 1150,
	'ui/src/lib/components/LogView.svelte': 1500,
	'ui/src/lib/components/PortForwardsView.svelte': 1050,
	'ui/src/lib/components/ResourceView.svelte': 1050,
	'ui/src/lib/state.svelte.ts': 1150,
	'ui/src/routes/+page.svelte': 1250
};

const root = path.resolve(__dirname, '..');
const files = execFileSync('git', ['ls-files', '-z', 'crates', 'ui/src', 'ui/src-tauri/src'], { cwd: root, encoding: 'utf8' })
	.split('\0')
	.filter((file) => /\.(rs|ts|svelte)$/.test(file))
	// Written by ts-rs, and a list of translations: neither is read from top to bottom.
	.filter((file) => !file.startsWith('ui/src/lib/api/generated/') && file !== 'ui/src/lib/i18n/de.ts');

const problems = [];
for (const file of files) {
	const lines = fs.readFileSync(path.join(root, file), 'utf8').split('\n').length - 1;
	const allowed = LONGER[file] ?? LIMIT;
	if (lines > allowed) problems.push(`${file} has ${lines} lines, more than the ${allowed} it may have: split it`);
	else if (file in LONGER && lines <= LIMIT) problems.push(`${file} is within ${LIMIT} lines now: remove it from LONGER in scripts/check-file-sizes.cjs`);
}
for (const file of Object.keys(LONGER)) {
	if (!files.includes(file)) problems.push(`${file} is gone: remove it from LONGER in scripts/check-file-sizes.cjs`);
}

if (problems.length) {
	console.error(problems.join('\n'));
	process.exit(1);
}
console.log(`${files.length} files are within their size limits`);
