## What's new

Kubri 1.13.4 fixes security problems found in a review. Updating is recommended, above all for a Kubri shared by a team:

- Helm upgrades with the stored chart can no longer write files outside the chart's folder on Windows.
- Values in the shell script of a k9s plugin are never run as commands.
- Explain keys and the Grafana token only go to the address they were saved for, and the Grafana token is never shown again.
- On a Kubri shared by a team, members can no longer point Explain, Prometheus, Grafana or Loki at an address of their own, see only the Loki logs they may read, read manifests only from public addresses, and open port-forwards only on 127.0.0.1.
- Claude Code and Codex run in a private folder nobody can prepare beforehand.
- Wrong passwords behind a proxy on the same computer, such as Tailscale Serve, count per browser.

It also adds **Edit…** for port-forward favorites, to change a favorite's target, ports, address or name.

The full list is in the [changelog](https://github.com/snaketech-tu/kubri/blob/main/CHANGELOG.md).

## Install

**macOS:** download the `.dmg` for your Mac (`aarch64` for Apple silicon, `x64` for Intel), open it and drag Kubri into Applications. Kubri is not signed by Apple yet, so macOS asks before opening it the first time: open it once, then choose **Open Anyway** under System Settings → Privacy & Security.

**Windows:** run the `-setup.exe` or the `.msi`. If SmartScreen warns about an unknown app, choose **More info** → **Run anyway**.

**Linux:** install the `.deb` (Debian, Ubuntu) or the `.rpm` (Fedora, openSUSE), or run the `.AppImage` on any distribution after making it executable.

**Browser:** run the Docker image `ghcr.io/snaketech-tu/kubri`, as described in [Running Kubri in the browser](https://github.com/snaketech-tu/kubri/blob/main/docs/WEB.md).
