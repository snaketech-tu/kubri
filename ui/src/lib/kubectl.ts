import type { ContainerImage, ContainerResources, DeleteOptions, DrainOptions, ObjectRef, ResourceRef } from './api';

/** What Kubri is about to do, in the terms `kubectl` needs. */
export type KubectlOp =
	| { op: 'describe' }
	| { op: 'yaml' }
	| { op: 'logs'; previous?: boolean; container?: string | null; workload?: boolean }
	| { op: 'decode' }
	| { op: 'shell'; container?: string | null }
	| { op: 'attach'; container?: string | null }
	| { op: 'debug'; container?: string | null; image?: string | null; copy?: boolean }
	| { op: 'nodeShell'; image?: string | null }
	| { op: 'memory'; container: string; memory?: string | null }
	| { op: 'resources'; containers: ContainerResources[] }
	| { op: 'portForward'; local?: number | null; remote?: number | null; address?: string | null }
	| { op: 'cordon' }
	| { op: 'uncordon' }
	| { op: 'drain'; options?: DrainOptions }
	| { op: 'trigger' }
	| { op: 'suspend'; suspend: boolean }
	| { op: 'edit' }
	| { op: 'scale'; replicas?: number | null }
	| { op: 'restart' }
	| { op: 'image'; images?: ContainerImage[] }
	| { op: 'labels'; labels?: Record<string, string | null>; annotations?: Record<string, string | null> }
	| { op: 'delete'; targets?: ObjectRef[]; options?: DeleteOptions }
	| { op: 'rollback'; deployment?: string | null; revision?: string | null; owner?: string | null };

/** Quotes a word for a POSIX shell only where it needs it. */
export function shellQuote(word: string): string {
	if (word !== '' && /^[A-Za-z0-9_./:=@%+,^-]+$/.test(word)) return word;
	return `'${word.replaceAll("'", `'\\''`)}'`;
}

/**
 * Quotes a file path. A Windows path is put in double quotes, which cmd.exe, PowerShell and a
 * POSIX shell all take, unless it holds a character one of them would read otherwise; such a rare
 * path gets POSIX single quotes, which cmd.exe does not take.
 */
/**
 * Which note goes with the kubectl commands for a context: `file` when they read it from
 * `kubeconfig`, a file of its own, and `check` when kubectl reads it otherwise and there is no
 * such file here; null when plain `--context` reaches it.
 */
export function kubectlNoteKind(keptApart: boolean | undefined, kubeconfig: string | null): 'file' | 'check' | null {
	if (!keptApart) return null;
	return kubeconfig ? 'file' : 'check';
}

export function pathQuote(path: string): string {
	if (path.includes('\\') && !/["$`%!]/.test(path)) return `"${path}"`;
	return shellQuote(path);
}

/** The resource as kubectl names it unambiguously: `pods`, `deployments.apps`. */
function kubectlResource(resource: Pick<ResourceRef, 'group' | 'plural'>): string {
	return resource.group ? `${resource.plural}.${resource.group}` : resource.plural;
}

/**
 * The flags that pick the context: `--context`, and `--kubeconfig` with the file kubectl needs
 * when the user's own kubeconfig would not find the context or would reach another cluster
 * with it (`ContextInfo.kubeconfig`).
 */
function contextFlags(context: string | null | undefined, kubeconfig: string | null | undefined, flag: string): string[] {
	return [...(kubeconfig ? ['--kubeconfig', pathQuote(kubeconfig)] : []), ...(context ? [flag, shellQuote(context)] : [])];
}

/** `kubectl` with `scope`, already quoted, then the namespace and `args`. */
function command(scope: string[], namespace: string | null | undefined, args: string[]): string {
	return ['kubectl', ...scope, ...[...(namespace ? ['-n', namespace] : []), ...args].map(shellQuote)].join(' ');
}

/** Keys to set as `key=value` and to remove as `key-`, as `kubectl label` takes them. */
function keyArgs(map: Record<string, string | null>): string[] {
	return Object.entries(map).map(([k, v]) => (v === null ? `${k}-` : `${k}=${v}`));
}

/**
 * The `kubectl` command that does what Kubri does for `op` on `target`, in `context`, read
 * from `kubeconfig` when the context needs a file of its own.
 * Values not known yet appear as placeholders in capitals, such as `REPLICAS`.
 */
export function kubectlCommand(
	context: string | null | undefined,
	target: ObjectRef,
	op: KubectlOp,
	kubeconfig?: string | null
): string {
	const ns = target.namespace ?? null;
	const ref = `${kubectlResource(target.resource)}/${target.name}`;
	const scope = contextFlags(context, kubeconfig, '--context');
	const run = (...args: string[]) => command(scope, ns, args);
	const container = (c?: string | null) => (c ? ['-c', c] : []);
	switch (op.op) {
		case 'describe':
			return run('describe', ref);
		case 'yaml':
			return run('get', ref, '-o', 'yaml');
		case 'edit':
			return run('edit', ref);
		case 'logs':
			return run('logs', ref, ...container(op.container), ...(op.workload ? ['--all-pods', '--prefix'] : []), ...(op.previous ? ['--previous'] : ['-f']));
		case 'decode':
			return run('get', ref, '-o', 'go-template={{range $k, $v := .data}}{{$k}}={{$v | base64decode}}{{"\\n"}}{{end}}');
		case 'shell':
			return run('exec', '-it', ref, ...container(op.container), '--', 'sh', '-c', 'bash || sh');
		case 'attach':
			return run('attach', '-it', ref, ...container(op.container));
		case 'debug':
			return op.copy
				? run('debug', target.name, `--copy-to=${target.name}-debug`, `--container=${op.container ?? 'CONTAINER'}`, '-it', '--', 'sh')
				: run('debug', '-it', target.name, `--image=${op.image || 'busybox'}`, ...(op.container ? [`--target=${op.container}`] : []));
		case 'memory':
			return run('set', 'resources', ref, '-c', op.container, `--limits=memory=${op.memory || 'MEMORY'}`);
		case 'resources': {
			// `set resources` takes one container and cannot remove a value; a patch does both.
			const [only] = op.containers;
			const removes = op.containers.some((c) => [...Object.values(c.requests), ...Object.values(c.limits)].includes(null));
			if (op.containers.length === 1 && !removes) {
				const flag = (name: string, values: Record<string, string | null>) => {
					const set = Object.entries(values);
					return set.length ? [`--${name}=${set.map(([k, v]) => `${k}=${v}`).join(',')}`] : [];
				};
				return run('set', 'resources', ref, '-c', only.container, ...flag('requests', only.requests), ...flag('limits', only.limits));
			}
			const containers = op.containers.map((c) => ({
				name: c.container,
				resources: Object.fromEntries(
					(['requests', 'limits'] as const).filter((part) => Object.keys(c[part]).length).map((part) => [part, c[part]])
				)
			}));
			const patch = { spec: { template: { spec: { containers: containers.length ? containers : [{ name: 'CONTAINER' }] } } } };
			return run('patch', ref, '--type=strategic', '-p', JSON.stringify(patch));
		}
		case 'nodeShell':
			return command(scope, null, ['debug', `node/${target.name}`, '-it', '--profile=sysadmin', `--image=${op.image || 'busybox'}`, '--', 'chroot', '/host', 'sh']);
		case 'portForward': {
			// Without a local port both pick any free one: kubectl takes `:80` for that, and `80` for 80:80.
			const ports = `${op.local || ''}:${op.remote ?? 'PORT'}`;
			const address = op.address && op.address !== '127.0.0.1' && op.address !== 'localhost' ? ['--address', op.address] : [];
			return run('port-forward', ref, ports, ...address);
		}
		case 'cordon':
		case 'uncordon':
			return command(scope, null, [op.op, target.name]);
		case 'drain': {
			const o = op.options ?? {};
			return command(scope, null, [
				'drain',
				target.name,
				...(o.ignoreDaemonsets ? ['--ignore-daemonsets'] : []),
				...(o.deleteEmptydirData ? ['--delete-emptydir-data'] : []),
				...(o.force ? ['--force'] : []),
				...(o.gracePeriodSeconds != null ? [`--grace-period=${o.gracePeriodSeconds}`] : [])
			]);
		}
		case 'trigger':
			return run('create', 'job', `--from=cronjob/${target.name}`, `${target.name}-manual`);
		case 'suspend':
			return run('patch', ref, '--type=merge', '-p', JSON.stringify({ spec: { suspend: op.suspend } }));
		case 'scale':
			return run('scale', ref, `--replicas=${op.replicas ?? 'REPLICAS'}`);
		case 'restart':
			return run('rollout', 'restart', ref);
		case 'image': {
			const images = op.images?.length ? op.images.map((i) => `${i.name}=${i.image}`) : ['CONTAINER=IMAGE'];
			return run('set', 'image', ref, ...images);
		}
		case 'labels': {
			const labels = keyArgs(op.labels ?? {});
			const annotations = keyArgs(op.annotations ?? {});
			const lines = [];
			if (labels.length || !annotations.length) lines.push(run('label', '--overwrite', ref, ...(labels.length ? labels : ['KEY=VALUE'])));
			if (annotations.length) lines.push(run('annotate', '--overwrite', ref, ...annotations));
			return lines.join('\n');
		}
		case 'delete': {
			const targets = op.targets?.length ? op.targets : [target];
			const o: DeleteOptions = op.options ?? {};
			const flags = [
				...(o.force ? ['--force'] : []),
				...(o.gracePeriodSeconds != null ? [`--grace-period=${o.gracePeriodSeconds}`] : []),
				...(o.propagation && o.propagation !== 'background' ? [`--cascade=${o.propagation}`] : [])
			];
			// One command per namespace, since kubectl takes one.
			const byNamespace = new Map<string | null, ObjectRef[]>();
			for (const t of targets) byNamespace.set(t.namespace ?? null, [...(byNamespace.get(t.namespace ?? null) ?? []), t]);
			return [...byNamespace]
				.map(([namespace, list]) =>
					command(scope, namespace, ['delete', ...list.map((t) => `${kubectlResource(t.resource)}/${t.name}`), ...flags])
				)
				.join('\n');
		}
		case 'rollback':
			return run('rollout', 'undo', op.owner ?? `deployments.apps/${op.deployment ?? 'DEPLOYMENT'}`, `--to-revision=${op.revision ?? 'REVISION'}`);
	}
}

/** The `helm` command for a rollback or an uninstall Kubri runs. */
export function helmCommand(
	context: string | null | undefined,
	release: { name: string; namespace: string },
	op: { op: 'rollback'; revision: number } | { op: 'uninstall' },
	kubeconfig?: string | null
): string {
	const args =
		op.op === 'rollback' ? ['helm', 'rollback', release.name, String(op.revision)] : ['helm', 'uninstall', release.name];
	return [...[...args, '-n', release.namespace].map(shellQuote), ...contextFlags(context, kubeconfig, '--kube-context')].join(' ');
}
