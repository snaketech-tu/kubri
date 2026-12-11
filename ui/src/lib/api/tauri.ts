import { Channel, invoke } from '@tauri-apps/api/core';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { writeQueue } from './queue';
import { caller } from './rpc';
import type { Backend, LogEvent, TableEvent, TerminalEvent, TerminalSession, UpdateProgress } from './types';

/** Opens a terminal with `command`; all terminals share the write, resize and close commands. */
function terminalChannel(
	command: string,
	args: Record<string, unknown>,
	onEvent: (event: TerminalEvent) => void
): TerminalSession {
	let id: number | null = null;
	let state: 'opening' | 'open' | 'exited' | 'closed' = 'opening';
	const input = writeQueue(
		(data) => invoke('terminal_write', { id, data }),
		() => {}
	);
	// Teardown is best-effort: the process or transport may have already gone.
	const closeNative = () => invoke('terminal_close', { id }).catch(() => {});
	// Output arrives as raw bytes, control messages as JSON.
	const channel = new Channel<ArrayBuffer | Exclude<TerminalEvent, { type: 'data' }>>();
	channel.onmessage = (msg) => {
		if (state === 'closed' || state === 'exited') return;
		if (!(msg instanceof ArrayBuffer) && msg.type === 'exit') {
			state = 'exited';
			input.close();
		}
		onEvent(msg instanceof ArrayBuffer ? { type: 'data', data: new Uint8Array(msg) } : msg);
	};
	invoke<number>(command, { ...args, onEvent: channel }).then(
		(opened) => {
			id = opened;
			if (state === 'closed') void closeNative();
			else if (state === 'opening') {
				state = 'open';
				input.start();
			}
		},
		(err: unknown) => {
			input.close();
			if (state === 'closed' || state === 'exited') return;
			state = 'exited';
			onEvent({ type: 'exit', message: String(err) });
		}
	);
	return {
		write: (data) => input.write(data),
		resize(cols, rows) {
			if (state === 'open') invoke('terminal_resize', { id, cols, rows }).catch(() => {});
		},
		close() {
			if (state === 'closed') return;
			state = 'closed';
			input.close();
			if (id !== null) void closeNative();
		}
	};
}

/** Talks to the Rust side of the desktop app through Tauri commands. */
export const tauriBackend: Backend = {
	call: caller((request) => invoke('call', { request })),
	chooseKubeconfigFiles: () => invoke('choose_kubeconfig_files'),
	addKubeconfigFiles: (paths) => invoke('add_kubeconfig_files', { paths }),
	removeKubeconfigFile: (path) => invoke('remove_kubeconfig_file', { path }),
	// The window takes dropped files itself, so the page gets their paths only through Tauri.
	onFileDrop: (on) =>
		getCurrentWebview().onDragDropEvent(({ payload }) => {
			if (payload.type === 'drop') on({ type: 'drop', paths: payload.paths });
			else on({ type: payload.type === 'leave' ? 'leave' : 'over' });
		}),
	takeSnapshot: (namespace) => invoke('take_snapshot', { namespace }),
	openSnapshot: async (file) =>
		invoke('open_snapshot', new Uint8Array(await file.arrayBuffer()), { headers: { 'x-name': encodeURIComponent(file.name) } }),
	agentConnection: () => invoke('agents_connection'),
	newAgentToken: () => invoke('agents_new_token'),
	agentRequests: () => invoke('agents_pending'),
	answerAgent: (id, allow) => invoke('agents_answer', { id, allow }),
	agentCalls: () => invoke('agents_calls'),
	explainKey: (provider) => invoke('explain_key', { provider }),
	setExplainKey: (provider, key) => invoke('set_explain_key', { provider, key }),
	explainPrompt: (subject) => invoke('explain_prompt', { subject }),
	explain: (text) => invoke('explain', { text }),

	watchTable(resource, namespace, scope, onEvent) {
		const channel = new Channel<TableEvent>();
		channel.onmessage = onEvent;
		const id = invoke<number>('watch_table', { resource, namespace, scope, onEvent: channel }).catch((err: unknown) => {
			onEvent({ type: 'error', message: String(err) });
			return null;
		});
		return () => {
			void id.then((id) => id !== null && invoke('unwatch', { id }));
		};
	},

	streamLogs(target, options, onEvent) {
		const channel = new Channel<LogEvent>();
		channel.onmessage = onEvent;
		const id = invoke<number>('logs', { target, options, onEvent: channel }).catch((err: unknown) => {
			onEvent({ type: 'error', source: null, message: String(err) });
			onEvent({ type: 'end' });
			return null;
		});
		return () => {
			void id.then((id) => id !== null && invoke('unwatch', { id }));
		};
	},

	openTerminal: (target, options, onEvent) => terminalChannel('terminal_open', { target, options }, onEvent),

	checkUpdate: (channel) => invoke('update_check', { channel }),
	installUpdate(onProgress) {
		const channel = new Channel<UpdateProgress>();
		channel.onmessage = onProgress;
		return invoke('update_install', { onProgress: channel });
	},
	openPlugin: (run, onEvent) => terminalChannel('plugin_open', { run }, onEvent),
	createLocalCluster: (request, onEvent) => terminalChannel('local_cluster_create', { request }, onEvent),
	openLocalTerminal: (options, onEvent) => terminalChannel('local_terminal_open', { options }, onEvent),
	desktop: true,
	openUrl: (url) => invoke('open_url', { url }),
	saveText: (name, text) => invoke('save_text', { name, text }),
	remote: {
		state: () => invoke('remote_state'),
		check: (provider, exposure) => invoke('remote_check', { provider, exposure }),
		start: (provider, exposure) => invoke('remote_start', { provider, exposure }),
		stop: () => invoke('remote_stop'),
		offer: () => invoke('remote_offer'),
		answer: (id, approval) => invoke('remote_answer', { id, approval }),
		remove: (id) => invoke('remote_remove', { id }),
		extend: (id) => invoke('remote_extend', { id }),
		activity: () => invoke('remote_activity')
	}
};
