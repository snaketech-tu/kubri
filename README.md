<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/banner-dark.svg">
    <img src="docs/assets/banner-light.svg" alt="Kubri: Kubernetes, by keyboard or mouse. Everything k9s does, as an app for your desktop or your browser." width="100%">
  </picture>
</p>

<p align="center">
  <a href="https://github.com/snaketech-tu/kubri/releases/latest"><img src="https://img.shields.io/github/v/release/snaketech-tu/kubri?label=release&color=4b64f4" alt="Latest release"></a>
  <a href="https://github.com/snaketech-tu/kubri/releases"><img src="https://img.shields.io/github/downloads/snaketech-tu/kubri/total?color=4b64f4" alt="Downloads"></a>
  <a href="https://github.com/snaketech-tu/kubri/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/snaketech-tu/kubri/ci.yml?branch=main&label=CI" alt="CI"></a>
  <a href="https://github.com/snaketech-tu/kubri/pkgs/container/kubri"><img src="https://img.shields.io/badge/docker-ghcr.io-4b64f4?logo=docker&logoColor=white" alt="Docker image"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/snaketech-tu/kubri?color=4b64f4" alt="License: Apache-2.0"></a>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Windows-0078D4" alt="Windows">
  <img src="https://img.shields.io/badge/macOS-000000?logo=apple&logoColor=white" alt="macOS">
  <img src="https://img.shields.io/badge/Linux-FCC624?logo=linux&logoColor=black" alt="Linux">
  <img src="https://img.shields.io/badge/Browser-4b64f4?logo=googlechrome&logoColor=white" alt="Browser">
  <img src="https://img.shields.io/badge/built%20with-Rust%20%C2%B7%20Tauri%20%C2%B7%20Svelte-20283d?logo=rust&logoColor=white" alt="Built with Rust, Tauri and Svelte">
</p>

<p align="center">
  <a href="https://snaketech-tu.github.io/kubri/demo/"><b>Live demo</b></a> ·
  <a href="#install"><b>Install</b></a> ·
  <a href="#features"><b>Features</b></a> ·
  <a href="#screenshots"><b>Screenshots</b></a> ·
  <a href="#coming-from-k9s"><b>Coming from k9s</b></a> ·
  <a href="#documentation"><b>Docs</b></a>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/kubri-tour-dark.gif">
  <img src="docs/assets/kubri-tour-light.gif" alt="A short tour of Kubri: the cluster overview, the command palette going to the Deployments of a namespace, a Deployment's pods, their JSON logs as a table of fields, a shell in a pod, and switching to another context">
</picture>

## Why Kubri

<table>
  <tr>
    <td width="33%" valign="top">
      <b>Everything k9s does</b><br>
      Every resource and CRD, live. Drill-downs, logs, shells, port-forwards, Pulses, XRay, RBAC, Helm, the sanitizer and benchmarks. Your k9s aliases, hotkeys, plugins and skins keep working.
    </td>
    <td width="33%" valign="top">
      <b>Keyboard or mouse</b><br>
      The keys you know from k9s: <kbd>:</kbd> opens the command palette and <kbd>?</kbd> lists every key. Or just click: the sidebar has the common kinds and tools, with the rest one click away, each action is a button, and a right click on a row shows them all.
    </td>
    <td width="33%" valign="top">
      <b>Desktop or browser</b><br>
      A small native app built with Rust and Tauri. Or a container for your team with a password sign-in, or a pod in the cluster with its own service account.
    </td>
  </tr>
</table>

<a id="install"></a>

## Install

### Desktop app

Download Kubri from the [latest release](https://github.com/snaketech-tu/kubri/releases/latest):

| System | File |
| --- | --- |
| Windows | `.msi` or `-setup.exe`; on Arm, `arm64-setup.exe` |
| macOS | `.dmg` |
| Linux | `.deb`, `.rpm` or `.AppImage` |

Kubri uses the kubeconfig on your computer, just like kubectl. It updates itself when a new version is out.

### In the browser, with Docker

```sh
docker run --rm -p 127.0.0.1:7878:7878 \
  --user "$(id -u)" \
  --mount "type=bind,src=$HOME/.kube/config,dst=/kubeconfig,readonly" -e KUBECONFIG=/kubeconfig \
  -e KUBRI_PASSWORD='a long password' \
  ghcr.io/snaketech-tu/kubri
```

Open <http://127.0.0.1:7878> and sign in with the password.

> [!TIP]
> If your kubeconfigs are several files in `~/.kube`, mount the whole folder instead and leave out `KUBECONFIG`: `--mount "type=bind,src=$HOME/.kube,dst=/home/kubri/.kube,readonly"`. Kubri then finds every kubeconfig in it. For Windows and more, see [With Docker](docs/WEB.md#with-docker).

### In a cluster

```sh
kubectl apply -f https://raw.githubusercontent.com/snaketech-tu/kubri/main/deploy/kubernetes.yaml
kubectl -n kubri create secret generic kubri-password --from-literal=password='a long password'
kubectl -n kubri port-forward svc/kubri 7878:80
```

Kubri then sees what its service account may see. [Running Kubri in the browser](docs/WEB.md#in-a-kubernetes-cluster) explains how to give it more rights and put it behind a proxy.

For a team, install the Helm chart with OpenID Connect: everyone signs in with their own account, works with their own Kubernetes permissions, and every change goes to an audit log. See [A Kubri for your team](docs/TEAMS.md).

<a id="features"></a>

## Features

<table>
  <tr>
    <td width="50%" valign="top">
      <b>Browse</b>
      <ul>
        <li>Every resource type and CRD, live, with the columns of <code>kubectl get</code></li>
        <li>k9s filters: regular expressions, <code>!</code> to invert, <code>-f</code> fuzzy, <code>-l app=web</code></li>
        <li>Drill down with <kbd>Enter</kbd>, jump to the owner, go back and forth</li>
        <li>CPU and memory against requests, limits and node capacity</li>
        <li>Your own columns per kind, JSONPath included</li>
      </ul>
    </td>
    <td width="50%" valign="top">
      <b>Change</b>
      <ul>
        <li>Create from templates, forms, files or the clipboard (<kbd>:new</kbd>)</li>
        <li>Delete, scale, restart, set images and roll back, one object or many</li>
        <li>Edit YAML with completion and field docs from the cluster's schema</li>
        <li>Every change as a server-side dry run with a diff first</li>
        <li>Clone objects to another namespace or cluster; cordon and drain nodes</li>
      </ul>
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>Debug</b>
      <ul>
        <li>Live logs of a pod or a whole workload, with JSON fields as columns and filters like <code>status>=500</code></li>
        <li>Shells, debug containers and node shells in a real terminal</li>
        <li>Logs and shells that keep running in a workspace while you browse</li>
        <li>The likely problem of a pod, with a fix to apply</li>
        <li>Port-forwards that survive pod restarts, with HTTP benchmarks</li>
      </ul>
    </td>
    <td valign="top">
      <b>Understand the cluster</b>
      <ul>
        <li>An overview of what needs attention, the topology as trees or a graph, and who may do what</li>
        <li>Helm: install, upgrade with a diff, compare revisions, roll back</li>
        <li>Prometheus, Grafana, Loki, Flux, Argo CD and cert-manager, found without setup</li>
        <li>What changed: rollouts, scaling and config changes as a timeline with diffs</li>
        <li>All your clusters on one page, with search across them</li>
        <li>Snapshots of a namespace or cluster to open offline</li>
      </ul>
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>Work safely</b>
      <ul>
        <li>A name and color per context, and a clear marker on production</li>
        <li>Read-only and locked contexts</li>
        <li>Missing permissions explained, with a Role to ask for</li>
        <li>What breaks before you delete something still in use</li>
        <li>Every action as the matching <code>kubectl</code> command</li>
      </ul>
    </td>
    <td valign="top">
      <b>Fits your setup</b>
      <ul>
        <li>Your k9s configuration, per context</li>
        <li>Views in YAML that give your CRDs columns, health and actions</li>
        <li>Fast with big clusters: 10,000 pods in about a second, <a href="docs/SPEED.md">measured in CI</a></li>
        <li>An MCP server so AI agents can read your clusters with your permissions</li>
        <li>Explain: ask your own model why a pod fails, and see first what is sent</li>
        <li>In English or German</li>
      </ul>
    </td>
  </tr>
</table>

<a id="screenshots"></a>

## Screenshots

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/screenshots/pods-dark.png">
  <img src="docs/assets/screenshots/pods-light.png" alt="Kubri listing the pods of a namespace, with CPU and memory against their requests">
</picture>

<table>
  <tr>
    <td width="50%" valign="top"><img src="docs/assets/screenshots/overview.png" alt="Cluster overview: pods and nodes, CPU and memory, and the objects that need attention"><br><b>Overview</b>: what needs attention first, with health and trends (<kbd>:pulses</kbd>)</td>
    <td width="50%" valign="top"><img src="docs/assets/screenshots/describe.png" alt="A crash-looping pod in the inspector beside the list"><br><b>Inspector</b>: status, the likely problem, events and previous logs beside the list</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img src="docs/assets/screenshots/logs.png" alt="A Deployment's merged logs as a table of JSON fields, filtered by status>=500"><br><b>Structured logs</b>: fields as columns, filters like <code>status>=500</code>, and a rate strip</td>
    <td width="50%" valign="top"><img src="docs/assets/screenshots/workspace.png" alt="The pod list with a shell and a Deployment's logs side by side in the workspace below"><br><b>Workspace</b>: logs and shells that keep running while you browse</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img src="docs/assets/screenshots/xray.png" alt="Topology: deployments down to their replica sets and pods"><br><b>Topology</b>: from a Deployment down to its pods (<kbd>:xray</kbd>)</td>
    <td width="50%" valign="top"><img src="docs/assets/screenshots/safety.png" alt="Setting an image on a production context: the banner, and the change as the API server would store it"><br><b>Production guard rails</b>: a colored context, and every change as a dry-run diff first</td>
  </tr>
</table>

<details>
<summary>More screenshots</summary>

<table>
  <tr>
    <td width="50%" valign="top"><img src="docs/assets/screenshots/palette.png" alt="The command palette suggesting resources"><br><b>Command palette</b>: <kbd>:</kbd> and any resource or command</td>
    <td width="50%" valign="top"><img src="docs/assets/screenshots/helm.png" alt="A Helm release with its objects, notes and revisions"><br><b>Helm</b>: releases, values, manifests, history and rollback</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img src="docs/assets/screenshots/rbac.png" alt="Access: a service account's role bindings and the rules they grant"><br><b>Access</b>: who may do what, from the role bindings (<kbd>:rbac</kbd>)</td>
    <td width="50%" valign="top"><img src="docs/assets/screenshots/editor.png" alt="Editing a Deployment's YAML with completion and field docs from the cluster's schema"><br><b>YAML editor</b>: completion and field docs, like <code>kubectl explain</code></td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img src="docs/assets/screenshots/explain.png" alt="Explain beside a crash-looping pod: the likely cause and how to fix it"><br><b>Explain</b>: ask your own model why a pod fails, after seeing what is sent</td>
    <td width="50%" valign="top"><img src="docs/assets/screenshots/agents.png" alt="Settings for AI agents: the MCP endpoint, the command for Claude Code and the log of tool calls"><br><b>AI agents</b>: Kubri as an MCP server, with every call logged (<kbd>:agents</kbd>)</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img src="docs/assets/screenshots/create.png" alt="Create with a Deployment's YAML and a form for its name, replicas, image, port and resources"><br><b>Create</b>: templates, short forms like <code>:new deploy web --image nginx</code> and forms that write the YAML</td>
    <td width="50%" valign="top"><img src="docs/assets/screenshots/helm-upgrade.png" alt="A Helm upgrade review: the changed values and the Deployment whose replicas and image change"><br><b>Helm upgrade</b>: change values and see every object that changes before you upgrade</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img src="docs/assets/screenshots/metrics.png" alt="A Deployment's CPU and memory per pod from Prometheus, against its request and limit, with a link to its Grafana dashboard"><br><b>Metrics</b>: Prometheus history against requests and limits, and the matching Grafana dashboard</td>
    <td width="50%" valign="top"><img src="docs/assets/screenshots/right-sizing.png" alt="Right-sizing: containers whose requests are far from their use, with suggested values"><br><b>Right-sizing</b>: what each container requests and uses, and what to set instead (<kbd>:rightsizing</kbd>)</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img src="docs/assets/screenshots/fleet.png" alt="Clusters: a card per context with its health, nodes, pods, workloads and requests, including unreachable ones"><br><b>Clusters</b>: every context side by side, even when some are down (<kbd>:fleet</kbd>)</td>
    <td width="50%" valign="top"><img src="docs/assets/screenshots/search.png" alt="Search for web across two contexts, listing Deployments, Services and Ingresses"><br><b>Search</b>: objects by name, label and field in several clusters at once (<kbd>:search</kbd>)</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img src="docs/assets/screenshots/graph.png" alt="Topology graph of a namespace: Ingresses, Services, a Deployment with its Secret and pod, and request paths with two broken links"><br><b>Topology graph</b>: how a namespace connects, and where a request path breaks (<kbd>:graph</kbd>)</td>
    <td width="50%" valign="top"><img src="docs/assets/screenshots/delete.png" alt="Deleting a Secret: the dialog warns it is used by a Deployment and by an Ingress for TLS"><br><b>Blast radius</b>: what breaks if you delete it, before you confirm</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img src="docs/assets/screenshots/changes.png" alt="What changed in a namespace: a ConfigMap's annotations, a Deployment's new environment variable shown as a diff, and a scale from 2 to 3, with the times Kubri was not watching"><br><b>What changed</b>: rollouts, scaling and config changes with their diffs (<kbd>:changes</kbd>)</td>
    <td width="50%" valign="top"><img src="docs/assets/screenshots/snapshot.png" alt="A snapshot of a namespace opened read-only, with a banner naming its context and time, showing the cluster overview"><br><b>Snapshots</b>: what you see, in one file anyone can open offline (<kbd>:snapshot</kbd>)</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img src="docs/assets/screenshots/views.png" alt="A custom resource list with Color, Size and Health columns from a view file, and its details with the view's health and Build section"><br><b>Views</b>: columns, health and details for any CRD from a YAML file (<kbd>:views</kbd>)</td>
    <td width="50%" valign="top"></td>
  </tr>
</table>

</details>

<a id="coming-from-k9s"></a>

## Coming from k9s

Kubri reads your k9s configuration and uses the same keys, so you can start right away. The ones you will use most:

| Key | What it does |
| --- | --- |
| <kbd>:</kbd> | Go to a resource or run a command, like `:deploy kube-system`, `:po shop app=web` or `:ctx prod` |
| <kbd>/</kbd> | Filter the list |
| <kbd>Enter</kbd> | Drill down, from a Deployment to its pods |
| <kbd>d</kbd> <kbd>y</kbd> <kbd>e</kbd> | Describe, YAML, edit |
| <kbd>l</kbd> <kbd>s</kbd> | Logs, shell |
| <kbd>Shift</kbd>+<kbd>F</kbd> | Port-forward |
| <kbd>Ctrl</kbd>+<kbd>`</kbd> | A [terminal](docs/TERMINAL.md) with `kubectl` and `helm` set to this context |
| <kbd>Ctrl</kbd>+<kbd>D</kbd> | Delete |
| <kbd>?</kbd> | All keys |

[Coming from k9s](docs/FROM-K9S.md) covers the first few minutes: what carries over, what works a little differently, and what there is besides. [Using your k9s configuration](docs/K9S.md) lists what Kubri covers and what it does not.

## Your kubeconfig

Kubri reads your kubeconfig the way kubectl does: a context that works with kubectl works in Kubri, and one that fails shows kubectl's error.

- **Where it looks:** the files in `KUBECONFIG`, or `~/.kube/config`. Kubri starts with your `current-context`.
- **More files:** in the desktop app, load them under **Kubeconfig files…** in the context switcher. Kubri remembers them. If your files are spread over `~/.kube`, [this example](docs/CLUSTERS.md#example-many-kubeconfig-files-spread-over-kube) puts them all in `KUBECONFIG`.
- **Switching:** pick a context in the top bar, or press <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd>.
- **Tools and plugins:** started from a desktop launcher, the app takes the environment of your login shell. So `helm`, credential plugins such as `aws` or `gke-gcloud-auth-plugin`, and k9s plugins are found as in a terminal. If `helm` is still not on that `PATH`, Kubri also looks where Helm's installers put it: Homebrew, `~/.local/bin`, `/usr/local/bin`, Snap and Nix on Linux and macOS, and winget, Chocolatey and Scoop on Windows.

<a id="documentation"></a>

## Documentation

<table>
  <tr>
    <td width="50%" valign="top">
      <b>Using Kubri</b>
      <ul>
        <li><a href="docs/SETUP.md">The setup</a>: language, clusters, AI agents, monitoring and guard rails on first start</li>
        <li><a href="docs/CREATE.md">Creating and changing</a>: Create, forms, cloning, Helm, columns, bulk changes and port-forwards</li>
        <li><a href="docs/DEBUGGING.md">Logs and debugging</a>: log search, the workspace, debug containers and suggested fixes</li>
        <li><a href="docs/TERMINAL.md">Local terminal</a>: a shell with <code>kubectl</code> and <code>helm</code> set to the context and namespace Kubri shows</li>
        <li><a href="docs/CLUSTERS.md">Several clusters</a>: the Clusters page, loading kubeconfig files, added contexts, search and compare</li>
        <li><a href="docs/TOPOLOGY.md">What depends on what</a>: the topology graph, request paths and delete warnings</li>
        <li><a href="docs/CHANGES.md">What changed</a> and <a href="docs/SNAPSHOTS.md">Snapshots</a></li>
        <li><a href="docs/CLI.md">On the command line</a>: <code>kubri lint</code> for CI, with SARIF for GitHub code scanning, and <code>kubri snapshot</code></li>
      </ul>
    </td>
    <td width="50%" valign="top">
      <b>Setting it up</b>
      <ul>
        <li><a href="docs/SETTINGS.md">Settings and guard rails</a>: context colors, production and read-only contexts, permissions</li>
        <li><a href="docs/INTEGRATIONS.md">Integrations</a>: Prometheus, Grafana, Loki, Flux, Argo CD, cert-manager and right-sizing</li>
        <li><a href="docs/FROM-K9S.md">Coming from k9s</a>, <a href="docs/K9S.md">your k9s configuration</a> and <a href="docs/VIEWS.md">views for custom resources</a></li>
        <li><a href="docs/AGENTS.md">AI agents (MCP)</a> and <a href="docs/EXPLAIN.md">Explain</a></li>
        <li><a href="docs/WEB.md">In the browser</a>: settings, sign-in, Docker, Kubernetes and reverse proxies</li>
        <li><a href="docs/REMOTE.md">Remote access</a>: use Kubri on your computer from your phone, through Tailscale, with every change confirmed by a passkey</li>
        <li><a href="docs/TEAMS.md">A Kubri for your team</a>: sign-in with OpenID Connect, each person's own permissions, the audit log and the Helm chart</li>
        <li><a href="docs/SPEED.md">Speed</a>: how fast Kubri is with 10,000 pods, and how to measure it yourself</li>
        <li><a href="docs/ROADMAP.md">Roadmap</a>: what is coming next</li>
      </ul>
    </td>
  </tr>
</table>

## Development

<details>
<summary>Build, run and test Kubri from source</summary>

| Part | Path | What it is |
| --- | --- | --- |
| Core | [`crates/kubri-core`](crates/kubri-core) | All Kubernetes access, built on [kube-rs](https://kube.rs), shared by both apps |
| Web server | [`crates/kubri-server`](crates/kubri-server) | Serves the UI and a REST and WebSocket API |
| Desktop app | [`ui/src-tauri`](ui/src-tauri) | [Tauri 2](https://tauri.app) shell that calls the core directly |
| UI | [`ui`](ui) | SvelteKit and TypeScript, used by both |

You need Rust (stable), Node.js 26 and pnpm. On Linux the desktop app also needs the [Tauri system dependencies](https://tauri.app/start/prerequisites/).

```sh
cd ui && pnpm install

# Desktop app with hot reload
pnpm tauri dev

# Browser: run the server and the Vite dev server (which proxies /api to it)
cargo run -p kubri-server      # from the repository root
pnpm dev                       # in ui/, then open http://localhost:5173
```

To serve a production build in the browser, run `pnpm build` in `ui/`, then `cargo run --release -p kubri-server` from the repository root and open <http://127.0.0.1:7878>. On localhost it asks for no password; on other addresses it does. [Running Kubri in the browser](docs/WEB.md) has the settings, the Docker image and how to run it in a cluster.

`docker build -t kubri .` builds the image. [Releasing](docs/RELEASING.md) describes how a version is published.

Checks that CI runs:

```sh
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
cd ui && pnpm check && pnpm test
```

</details>

Want to help? [Contributing](CONTRIBUTING.md) explains how.

## Feedback

Something wrong or missing? [Report a problem](https://github.com/snaketech-tu/kubri/issues/new?template=bug.yml) or [suggest an idea](https://github.com/snaketech-tu/kubri/issues/new?template=idea.yml). From inside Kubri, the links at the bottom of the help (<kbd>?</kbd>) or `:feedback` open the same forms with your version and system filled in. Found a security problem? Please report it privately, as [SECURITY.md](SECURITY.md) describes.

## License

Kubri is licensed under the [Apache License 2.0](LICENSE).
