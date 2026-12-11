// Remote access end to end: the desktop app publishes itself through a stand-in for Tailscale,
// and a phone (Chromium with a virtual passkey) pairs, signs in and works with the cluster.
// See scripts/e2e/README.md.
//
//   xvfb-run node scripts/e2e/remote.cjs
//
// Environment:
//   KUBECONFIG         the cluster (the first file counts)
//   KUBRI_DESKTOP      the app to start (target/debug/kubri)
//   TAURI_DRIVER       tauri-driver to run (tauri-driver)
//   PLAYWRIGHT_MODULE  where to load Playwright from (playwright)
//   E2E_ARTIFACTS      where screenshots of a failure go (e2e-artifacts)
const { spawn, execFileSync } = require('node:child_process');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const http = require('node:http');
const https = require('node:https');
const net = require('node:net');
const os = require('node:os');
const path = require('node:path');
const { chromium, devices } = require(process.env.PLAYWRIGHT_MODULE || 'playwright');

const root = path.resolve(__dirname, '../..');
const app = path.resolve(process.env.KUBRI_DESKTOP || path.join(root, 'target/debug/kubri'));
const artifacts = path.resolve(process.env.E2E_ARTIFACTS || 'e2e-artifacts');
const driverPort = 4444;
const driverUrl = `http://127.0.0.1:${driverPort}`;
const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

// The computer's name in the tailnet. Port 443 is taken, so Kubri publishes on 8443, which a
// test may listen on without root.
const HOST = 'kubri-e2e.tail0e2e.ts.net';
const PORT = 8443;
const LOGIN = 'e2e@example.com';
const NAMESPACE = 'e2e-remote';

const home = fs.mkdtempSync(path.join(os.tmpdir(), 'kubri-remote-'));
const kubeconfig = path.join(home, 'kubeconfig');
fs.copyFileSync((process.env.KUBECONFIG || path.join(os.homedir(), '.kube/config')).split(path.delimiter)[0], kubeconfig);
const kubectl = (...args) => execFileSync('kubectl', ['--kubeconfig', kubeconfig, ...args], { encoding: 'utf8' }).trim();
kubectl('config', 'rename-context', kubectl('config', 'current-context'), 'e2e-remote');

/** A stand-in for Tailscale's command-line tool, first on the app's PATH. */
function fakeTailscale() {
	const dir = path.join(home, 'tailscale');
	fs.mkdirSync(dir);
	const status = {
		BackendState: 'Running',
		Self: { DNSName: `${HOST}.`, UserID: 1, CapMap: { https: null, funnel: null } },
		CertDomains: [HOST],
		User: { 1: { LoginName: LOGIN } }
	};
	fs.writeFileSync(path.join(dir, 'status.json'), JSON.stringify(status));
	// `serve` runs in the foreground like the real one: it prints the address, then waits.
	const script = `#!/bin/sh
dir=$(dirname "$0")
echo "$@" >> "$dir/args"
case "$1" in
status) cat "$dir/status.json"; exit 0 ;;
serve|funnel)
  if [ "$2" = "--https=443" ]; then echo "foreground listener already exists for port 443" >&2; exit 1; fi
  echo "Available within your tailnet:"; echo; echo "https://${HOST}:${PORT}/"; echo "|-- proxy $3"
  exec sleep 3600 ;;
esac
exit 2
`;
	fs.writeFileSync(path.join(dir, 'tailscale'), script, { mode: 0o755 });
	return dir;
}

/** The port Kubri asked Tailscale to forward to. */
function kubriPort(dir) {
	const lines = fs.readFileSync(path.join(dir, 'args'), 'utf8').trim().split('\n');
	const serve = lines.reverse().find((line) => /^serve --https=8443 /.test(line));
	assert.ok(serve, `Kubri did not publish on ${PORT}:\n${lines.join('\n')}`);
	return Number(serve.match(/127\.0\.0\.1:(\d+)/)[1]);
}

/** A certificate for the tailnet name, and its key's hash for Chromium to trust. */
function certificate() {
	const key = path.join(home, 'key.pem');
	const cert = path.join(home, 'cert.pem');
	execFileSync('openssl', ['req', '-x509', '-newkey', 'ec', '-pkeyopt', 'ec_paramgen_curve:prime256v1', '-nodes', '-days', '1', '-subj', `/CN=${HOST}`, '-addext', `subjectAltName=DNS:${HOST}`, '-keyout', key, '-out', cert], { stdio: 'ignore' });
	const der = execFileSync('openssl', ['x509', '-in', cert, '-pubkey', '-noout']);
	const spki = execFileSync('openssl', ['pkey', '-pubin', '-outform', 'der'], { input: der });
	const hash = require('node:crypto').createHash('sha256').update(spki).digest('base64');
	return { key: fs.readFileSync(key), cert: fs.readFileSync(cert), hash };
}

/** What Tailscale Serve does: TLS for the name, then plain HTTP to Kubri with who sent it. */
function proxy(tls, port) {
	const headers = (incoming) => ({ ...incoming, 'tailscale-user-login': LOGIN, 'x-forwarded-for': '100.64.0.2' });
	const server = https.createServer(tls, (req, res) => {
		const forward = http.request({ host: '127.0.0.1', port, method: req.method, path: req.url, headers: headers(req.headers) }, (reply) => {
			res.writeHead(reply.statusCode, reply.headers);
			reply.pipe(res);
		});
		forward.on('error', () => res.destroy());
		req.pipe(forward);
	});
	server.on('upgrade', (req, socket, head) => {
		const forward = net.connect(port, '127.0.0.1', () => {
			let raw = `${req.method} ${req.url} HTTP/1.1\r\n`;
			for (const [name, value] of Object.entries(headers(req.headers))) raw += `${name}: ${value}\r\n`;
			forward.write(`${raw}\r\n`);
			forward.write(head);
			socket.pipe(forward).pipe(socket);
		});
		forward.on('error', () => socket.destroy());
		socket.on('error', () => forward.destroy());
	});
	return new Promise((resolve) => server.listen(PORT, '127.0.0.1', () => resolve(server)));
}

// The desktop app, through tauri-driver.
let driver;
let session;
async function webdriver(method, url, body) {
	const response = await fetch(`${driverUrl}${url}`, { method, headers: { 'content-type': 'application/json' }, body: body ? JSON.stringify(body) : undefined });
	const json = await response.json();
	if (!response.ok) throw new Error(`${method} ${url}: ${JSON.stringify(json.value ?? json)}`);
	return json.value;
}
const desktop = (script, ...args) => webdriver('POST', `/session/${session}/execute/sync`, { script, args });
const desktopText = () => desktop('return document.body.innerText');
async function until(what, check, ms = 30_000) {
	const started = Date.now();
	for (;;) {
		const value = await check().catch(() => null);
		if (value) return value;
		if (Date.now() - started > ms) throw new Error(`timed out waiting for ${what}`);
		await pause(250);
	}
}
async function desktopClick(selector, label) {
	const clicked = await desktop(
		'const el = [...document.querySelectorAll(arguments[0])].find((e) => e.textContent.trim().includes(arguments[1])); el?.click(); return !!el;',
		selector,
		label
	);
	assert.ok(clicked, `the desktop app shows no ${selector} "${label}"`);
}
const remoteState = () =>
	webdriver('POST', `/session/${session}/execute/async`, {
		script: 'const done = arguments[arguments.length - 1]; window.__TAURI_INTERNALS__.invoke("remote_state").then(done, (e) => done({ error: String(e) }));',
		args: []
	});

/** Runs a command of the palette in the desktop app, as typing `:` and its name does. */
async function desktopCommand(name) {
	// Just after the app starts, `:` can come before the page listens for keys, or while an
	// overlay ignores them: send it again until the palette's input has the focus.
	await until('the command palette', () =>
		desktop(`
			if (document.activeElement?.tagName === 'INPUT') return true;
			window.dispatchEvent(new KeyboardEvent('keydown', { key: ':', bubbles: true, cancelable: true }));
			return false;
		`)
	);
	await desktop(`const input = document.activeElement; input.value = arguments[0]; input.dispatchEvent(new Event('input', { bubbles: true }))`, name);
	await pause(300);
	await desktop(`document.activeElement.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }))`);
}

async function startDesktop(tailscale) {
	driver = spawn(process.env.TAURI_DRIVER || 'tauri-driver', ['--port', String(driverPort)], {
		env: {
			...process.env,
			PATH: `${tailscale}${path.delimiter}${process.env.PATH}`,
			KUBECONFIG: kubeconfig,
			XDG_CONFIG_HOME: path.join(home, 'config'),
			XDG_DATA_HOME: path.join(home, 'data'),
			K9S_CONFIG_DIR: path.join(home, 'k9s'),
			WEBKIT_DISABLE_DMABUF_RENDERER: '1'
		},
		stdio: 'inherit'
	});
	await until('tauri-driver', () => fetch(`${driverUrl}/status`).then(() => true), 10_000);
	session = (await webdriver('POST', '/session', { capabilities: { alwaysMatch: { browserName: 'wry', 'tauri:options': { application: app } } } })).sessionId;
	await until('the overview', async () => /Ready nodes/.test(await desktopText()), 60_000);
	// English, and no tour.
	await desktop(`localStorage.setItem('kubri.tour', 'seen'); localStorage.setItem('kubri.language', 'en'); location.reload();`).catch(() => {});
	await until('the overview again', async () => /Ready nodes/.test(await desktopText()), 60_000);
}

/** A phone: Chromium the size of one, trusting the test certificate, with a virtual passkey. */
async function startPhone(tls) {
	const { defaultBrowserType: _, ...phone } = devices['Pixel 7'];
	const context = await chromium.launchPersistentContext(fs.mkdtempSync(path.join(home, 'phone-')), {
		...phone,
		locale: 'en-US',
		args: ['--no-proxy-server', `--host-resolver-rules=MAP ${HOST} 127.0.0.1`, `--ignore-certificate-errors-spki-list=${tls.hash}`]
	});
	const page = context.pages()[0] ?? (await context.newPage());
	await page.addInitScript(() => localStorage.setItem('kubri.tour', 'seen'));
	const cdp = await context.newCDPSession(page);
	await cdp.send('WebAuthn.enable');
	await cdp.send('WebAuthn.addVirtualAuthenticator', {
		options: { protocol: 'ctap2', transport: 'internal', hasResidentKey: true, hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true }
	});
	return { context, page };
}

async function pair(page, url) {
	await page.goto(url);
	await page.getByRole('heading', { name: 'Pair this device' }).waitFor();
	assert.equal(await page.evaluate(() => location.hash), '', 'the pairing token stays in the address bar');
	await page.getByRole('button', { name: 'Ask to pair' }).click();
	await page.getByRole('heading', { name: 'Approve it at the computer' }).waitFor();
	const code = (await page.locator('.code').innerText()).replace(/\s/g, '');

	await until('the approval at the computer', async () => /A new device wants to use Kubri/.test(await desktopText()));
	const shown = await desktop(`return document.querySelector('dialog[open] .code strong')?.textContent ?? ''`);
	assert.equal(shown.replace(/\s/g, ''), code, 'both screens show the same code');
	await desktopClick('dialog[open] label', 'Look and change');
	await desktopClick('dialog[open] button', 'Approve');

	await page.getByRole('button', { name: 'Make a passkey' }).click();
	await connected(page);
}

/** Waits until the phone is connected to the cluster; Esc before that would stop connecting. */
const connected = (page) => page.getByText('Live · e2e-remote').first().waitFor({ timeout: 30_000 });

/** Types a command into the phone's palette. */
async function phoneCommand(page, name) {
	await page.keyboard.press('Escape');
	await page.keyboard.type(':');
	await page.waitForTimeout(300);
	await page.keyboard.type(name);
	await page.waitForTimeout(300);
	await page.keyboard.press('Enter');
}

async function openRow(page, name) {
	const row = page.getByText(name).filter({ visible: true }).first();
	await row.waitFor({ timeout: 30_000 });
	await row.click();
	await page.waitForTimeout(500);
}

const replicas = () => kubectl('-n', NAMESPACE, 'get', 'deployment', 'web', '-o', 'jsonpath={.spec.replicas}');
const confirmSheet = (page) => page.getByRole('heading', { name: 'Confirm with your passkey' });

async function scale(page) {
	await phoneCommand(page, `deploy ${NAMESPACE}`);
	await openRow(page, /^web$/);
	const ask = async (count) => {
		await page.keyboard.press('s');
		await page.locator('dialog[open] input[type=number]').first().fill(String(count));
		await page.keyboard.press('Enter');
		await confirmSheet(page).waitFor();
	};
	// Not confirmed: nothing changes.
	await ask(3);
	await page.getByRole('button', { name: 'Cancel' }).last().click();
	await page.getByText('Not confirmed with your passkey').first().waitFor();
	assert.equal(replicas(), '1');
	await page.keyboard.press('Escape');
	// Confirmed with the passkey: the change reaches the cluster.
	await ask(2);
	await page.getByRole('button', { name: 'Confirm', exact: true }).click();
	await until('2 replicas', async () => replicas() === '2');
}

async function secret(page) {
	await phoneCommand(page, `secrets ${NAMESPACE}`);
	await openRow(page, /^db$/);
	await page.getByText('hidden, 6 bytes').first().waitFor();
	assert.ok(!(await page.content()).includes('hunter'), 'the value reached the phone before it was shown');
	await page.getByRole('button', { name: 'Show values' }).click();
	await confirmSheet(page).waitFor();
	await page.getByRole('button', { name: 'Confirm', exact: true }).click();
	await page.getByText('hunter', { exact: true }).first().waitFor();
}

async function shell(page) {
	await phoneCommand(page, `pods ${NAMESPACE}`);
	await openRow(page, /^web-/);
	await page.keyboard.press('s');
	await confirmSheet(page).waitFor();
	await page.getByRole('button', { name: 'Confirm', exact: true }).click();
	await page.getByText('Connected to').first().waitFor({ timeout: 30_000 });
	await page.locator('.xterm').first().click();
	await page.keyboard.type('echo remote-$((40+2))');
	await page.keyboard.press('Enter');
	await until('the shell answers', async () => (await page.locator('.xterm-rows').first().innerText()).includes('remote-42'));
	await page.keyboard.press('Escape');
}

async function signInAgain(page) {
	await page.getByRole('button', { name: 'Sign out' }).click();
	await page.getByRole('button', { name: 'Sign in with passkey' }).click();
	await connected(page);
	assert.equal(await confirmSheet(page).count(), 0, 'signing in again asked for the passkey');
}

(async () => {
	// What an earlier run left behind goes first.
	kubectl('delete', 'namespace', NAMESPACE, '--ignore-not-found', '--timeout=180s');
	kubectl('create', 'namespace', NAMESPACE);
	kubectl('-n', NAMESPACE, 'create', 'secret', 'generic', 'db', '--from-literal=password=hunter');
	kubectl('-n', NAMESPACE, 'create', 'deployment', 'web', '--image=busybox:1.36', '--', 'sleep', '3600');
	kubectl('-n', NAMESPACE, 'rollout', 'status', 'deployment/web', '--timeout=180s');
	const tailscale = fakeTailscale();
	const tls = certificate();
	let server;
	let phone;
	try {
		await startDesktop(tailscale);
		await desktopCommand('remote');
		await until('Tailscale to be ready', async () => /Tailscale is ready/.test(await desktopText()));
		await desktopClick('dialog[open] button', 'Start server');
		const state = await until('the pairing code', async () => (await remoteState())?.status?.offer?.url);
		assert.ok(state.startsWith(`https://${HOST}:${PORT}/#pair=`), state);
		server = await proxy(tls, kubriPort(tailscale));

		phone = await startPhone(tls);
		const { page } = phone;
		await pair(page, state);
		console.log('The phone paired and signed in with its passkey.');
		await scale(page);
		console.log('A change needs the passkey, and with it reaches the cluster.');
		await secret(page);
		console.log('Secret values stay hidden until the passkey shows them.');
		await shell(page);
		console.log('A shell opens after the passkey.');
		await signInAgain(page);
		console.log('The phone signs in again with its passkey.');
		const devices = (await remoteState()).status.devices;
		assert.ok(devices.some((d) => d.online), `the computer lists no connected device: ${JSON.stringify(devices)}`);
	} catch (err) {
		console.error(err);
		process.exitCode = 1;
		fs.mkdirSync(artifacts, { recursive: true });
		await phone?.page.screenshot({ path: path.join(artifacts, 'remote-phone.png') }).catch(() => {});
		if (session) {
			const png = await webdriver('GET', `/session/${session}/screenshot`).catch(() => null);
			if (png) fs.writeFileSync(path.join(artifacts, 'remote-desktop.png'), Buffer.from(png, 'base64'));
		}
	} finally {
		await phone?.context.close().catch(() => {});
		server?.close();
		if (session) await webdriver('DELETE', `/session/${session}`).catch(() => {});
		driver?.kill('SIGTERM');
		try {
			kubectl('delete', 'namespace', NAMESPACE, '--wait=false');
		} catch {
			// The cluster goes away with the job.
		}
	}
})();
