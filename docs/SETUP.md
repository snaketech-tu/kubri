# The setup

The first time Kubri starts, a setup walks through what Kubri needs, one step at a time. Every step can be skipped. To open it again, type `:setup`, choose **Open the setup** in the help (`?`) or at the top of **Settings**. Whatever it sets can also be changed in the settings later.

It does not open for someone who used Kubri before the setup existed, on a [remote device](REMOTE.md), or on a [Kubri shared by a team](TEAMS.md).

## The steps

1. **Welcome.** The language and light or dark. Changing the language starts Kubri again, and the setup goes on at the same step.
2. **Clusters.** The contexts in your kubeconfig, whether each one answers, and a box to mark the production ones. Kubri suggests names such as `prod-eu`, but marks nothing by itself. Without a cluster, load a kubeconfig file, start a cluster on this computer or open the demo.
3. **AI agents.** The agents Kubri finds on this computer: Claude Code, Codex, Gemini CLI, Antigravity, Cursor, Claude Desktop and VS Code. Choose what each may do and **Add…** it; Kubri shows the entry and the file before it writes them. Below that, choose who answers **Explain**. See [AI agents](AGENTS.md#adding-kubri-to-an-app) for what changes in each app.
4. **Monitoring.** Whether the connected cluster has Prometheus, Grafana and Loki, and an address for one Kubri did not find. See [Integrations](INTEGRATIONS.md).
5. **Safety.** Read-only for the production contexts, the contexts where AI agents may change things, whether `helm` was found, and whether [remote access](REMOTE.md) is on.
6. **Done.** **Show the quick tour** or **Start**.

## In the browser

kubri-server shows the same setup. AI agents are found and added only when the server runs on your own computer with `KUBRI_LOCAL_TERMINAL=true`; otherwise the step points to **Settings → AI agents**, where the commands to paste are.
