# AI agents (MCP)

Kubri is an [MCP](https://modelcontextprotocol.io) server. AI agents such as Claude Code, Claude Desktop, Cursor or an IDE assistant can look at your clusters through it, with your own permissions and Kubri's guard rails. Open **Settings → AI agents** (or `:agents`) for the commands and configuration to paste into an agent, or let the [setup](SETUP.md) (`:setup`) add Kubri to the agents it finds.

## Two ways to connect

| | The agent starts Kubri (stdio) | Through the running Kubri (HTTP) |
| --- | --- | --- |
| Set up | The agent runs Kubri's program with `--mcp`: `kubri --mcp` for the desktop app, `kubri-server --mcp` for the server. | Turn on **Serve MCP on this computer**. The desktop app listens on `http://127.0.0.1:7879/mcp` (the port can be changed), the web server on its own address at `/mcp`. |
| Sign-in | None: it runs as you, on your computer. | A token, sent as `Authorization: Bearer …`. **New token** makes another and locks out the old one. |
| Changes | Never: no Kubri window can confirm them. | Only on contexts that allow them, each one confirmed in the Kubri window. |

Settings → AI agents shows the exact command for Claude Code (`claude mcp add …`) and the JSON for other clients, with the right path and token.

## Agents by name

Under **Your agents**, add each agent you use by name, such as Codex or Claude Code. Each one gets:

- **Its own rights.** **Only read** sets it up over stdio, with `--agent` and its id after `--mcp` (`kubri --mcp --agent codex`), so it works while the Kubri window is closed. **Read and change** sets it up over HTTP. It may then change contexts that allow agents to, as described below.
- **Its own token**, for HTTP. **New token** locks out that agent alone, and **Remove** locks it out for good, without setting up the others again.
- **Its own choice about Secret values.**

Its name shows in the list of tool calls and in the window that asks you to allow a change. Agents not added by name share one token and the settings under **Other agents**.

### Adding Kubri to an app

**Set up…** next to an agent lists the apps Kubri found on this computer: Claude Code, Codex, Gemini CLI, Antigravity, Cursor, Claude Desktop and VS Code. **Add…** shows the entry Kubri will write and where, and writes it when you confirm. Restart the app afterwards.

| App | Where Kubri writes |
| --- | --- |
| Claude Code | Runs `claude mcp add --scope user kubri …` |
| Codex | `~/.codex/config.toml` |
| Gemini CLI | `~/.gemini/settings.json` |
| Antigravity | `~/.gemini/config/mcp_config.json` |
| Cursor | `~/.cursor/mcp.json` |
| Claude Desktop | `claude_desktop_config.json` in Claude's settings folder. It starts Kubri itself, so only agents that only read. |
| VS Code | `mcp.json` in VS Code's user settings folder |

Kubri changes only its own entry, `kubri`, and leaves other servers, settings and the order of the file as they were. It keeps the old file next to it as `<name>.kubri-backup`. A JSON file with comments is left alone: add the lines by hand. An agent that may change things connects only to Kubri on this computer, with its own token. The web server offers this only when it runs on your own computer, with `KUBRI_LOCAL_TERMINAL=true`, and never in team mode.

## Tools

| Tool | What it does |
| --- | --- |
| `list_contexts` | The contexts in the kubeconfig, their names and labels in Kubri, and whether agents may change them. |
| `list_resource_types` | The resource types the cluster serves, custom resources included. |
| `list_objects` | A list with the columns of `kubectl get`, by namespace, label or field selector, paged. |
| `get_object` | One object as YAML. |
| `get_events` | The events about one object. |
| `get_logs` | The last lines of a pod's log, or of every pod of a workload or Service. |
| `diagnose_pod` | Why a pod fails: crashing or waiting containers, exit codes, scheduling problems, warning events and the crashed container's last log lines. |
| `check_problems` | The report of Checks, with score and grade. |
| `show_tree` | XRay: workloads down to their pods, containers and what they use. |
| `can_i` | Whether you may do something, like `kubectl auth can-i`. |
| `cluster_health` | Pulses: health per kind, usage and recent warnings. |
| `get_metrics` | CPU, memory, restarts, network and request rates of a pod, workload, node or namespace over the last hours, from Prometheus. |
| `query_prometheus` | Runs a PromQL query over the last hours; min, average, max and latest per series. |
| `what_changed` | What Kubri recorded in the last hours: rollouts, image changes, scaling, ConfigMap and Secret keys, nodes, deletions and warnings (see [CHANGES.md](CHANGES.md)). |
| `scale`, `restart`, `set_image`, `delete_object` | Changes, only over HTTP and only where allowed (see below). |

Resources can be named as with kubectl: `pods`, `po`, `deploy`, `deployments.apps` or a kind. Each tool takes an optional `context`; without it, tools work on your kubeconfig's current context. The agent has a Kubri of its own, so switching contexts there never changes the context you have open in Kubri.

## What agents may not do

- **Change a cluster, by default.** A context allows changes only when **AI agents may change it** is on in its settings. Production contexts never allow it, nor do read-only ones, locked ones, or any context when Kubri runs with `--read-only` or the k9s `readOnly` setting. Namespaces marked as production are never changed either. These rules are enforced in Kubri's core, not only by hiding the tools.
- **Change anything without you.** Each change waits for **Allow** in the Kubri window, which shows what will happen and the equivalent `kubectl` command. With no window open, or no answer within two minutes, the change is refused.
- **Change anything, as a named agent that only reads.** A named agent needs **Read and change** on top of a context that allows it.
- **Read Secret values.** Agents see a Secret's keys and sizes. **Secret values** for a named agent, or **Other agents may read Secret values**, lifts this.
- **Do more than you may.** Every call goes to the cluster with your credentials, so RBAC applies as it does to you.
- **Flood their context.** Lists default to 100 rows and logs to 100 lines per container. Any result is cut after about 60 KB, with a note on how to ask for less.

Every call, from either way of connecting, is logged with its arguments, context and outcome in `agent-calls.jsonl` in Kubri's config folder (see [Settings](SETTINGS.md#where-the-file-is)). The latest calls are listed under Settings → AI agents.
