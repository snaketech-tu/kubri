## What's new

This update fixes problems found in a review.

- **kubri-server serves MCP only when asked.** AI agents can connect to `/mcp` on kubri-server only when it is started with `--agents` or `KUBRI_AGENTS=true`, because they act with the server's own credentials.
- **Copied kubectl commands reach the right cluster.** For a context that kubectl names differently, or one from a file chosen or added in Kubri, the desktop app adds `--kubeconfig` with a file that holds just that context.
- **Protections stay with their cluster.** Production, locked and read-only settings follow the cluster they were made for when a context gets another name, and a context that takes over the old name does not get them.
- Updated dependencies, among them Tauri 2.13.1 and Svelte 5.61.

**Before you update kubri-server:** if AI agents connect to it, start it with `--agents` or set `KUBRI_AGENTS=true` (with Helm, under `extraEnv`). Without it, agents can no longer connect. The desktop app needs nothing.

The full list is in the [changelog](https://github.com/snaketech-tu/kubri/blob/main/CHANGELOG.md).

## Install

**macOS:** download the `.dmg` for your Mac (`aarch64` for Apple silicon, `x64` for Intel), open it and drag Kubri into Applications. Kubri is not signed by Apple yet, so macOS asks before opening it the first time: open it once, then choose **Open Anyway** under System Settings → Privacy & Security.

**Windows:** run the `-setup.exe` or the `.msi`. If SmartScreen warns about an unknown app, choose **More info** → **Run anyway**.

**Linux:** install the `.deb` (Debian, Ubuntu) or the `.rpm` (Fedora, openSUSE), or run the `.AppImage` on any distribution after making it executable.

**Browser:** run the Docker image `ghcr.io/snaketech-tu/kubri`, as described in [Running Kubri in the browser](https://github.com/snaketech-tu/kubri/blob/main/docs/WEB.md).
