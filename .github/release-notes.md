## What's new

This update makes clusters with restricted permissions calmer on the Clusters page and updates dependencies.

- Clusters where permissions keep some or all resources from being listed now show as **Limited access** with expandable details instead of yellow warning text on every card and table row.
- Real workload warnings stand out on their own, sort ahead of limited-access clusters, and have their own filter pill separate from **with limited access**.
- Contexts limited to specific namespaces no longer show a node-permission error on healthy cards.
- Updated Rust and UI dependencies, including kube 5.3, rusqlite 0.44 and Svelte 5.60.

Nothing needs doing when you update.

The full list is in the [changelog](https://github.com/snaketech-tu/kubri/blob/main/CHANGELOG.md).

## Install

**macOS:** download the `.dmg` for your Mac (`aarch64` for Apple silicon, `x64` for Intel), open it and drag Kubri into Applications. Kubri is not signed by Apple yet, so macOS asks before opening it the first time: open it once, then choose **Open Anyway** under System Settings → Privacy & Security.

**Windows:** run the `-setup.exe` or the `.msi`. If SmartScreen warns about an unknown app, choose **More info** → **Run anyway**.

**Linux:** install the `.deb` (Debian, Ubuntu) or the `.rpm` (Fedora, openSUSE), or run the `.AppImage` on any distribution after making it executable.

**Browser:** run the Docker image `ghcr.io/snaketech-tu/kubri`, as described in [Running Kubri in the browser](https://github.com/snaketech-tu/kubri/blob/main/docs/WEB.md).
