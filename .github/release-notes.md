## What's new

This update keeps port-forwards running through rollouts, shows what fails right now, and makes many clusters easier to handle.

- Port-forwards move to a new pod when theirs goes away, and wait for one when none is ready.
- Port-forward groups start together and can be shared with a team as a file kept in git.
- Lists, the Describe tab and the status bar show the port-forwards that run.
- Needs attention lists what fails right now, not only warnings.
- The Clusters page finds, sorts and filters clusters, and acts on them from a menu.
- Contexts with the same name in different kubeconfig files all show, each named after its file.
- Grafana dashboards can be pasted, with fixed values per context.
- The Overview opens Grafana, Prometheus, Alertmanager, Loki and Argo CD in the browser.
- Explain can use Antigravity.
- AI agents can connect without turning anything on first.
- The settings are on five pages.
- The desktop app can offer betas of the next release, under **Updates** in the settings.

Nothing needs doing when you update. The Grafana token moves to its own file, so if you go back to 1.14.1, type it again.

The full list is in the [changelog](https://github.com/snaketech-tu/kubri/blob/main/CHANGELOG.md).

## Install

**macOS:** download the `.dmg` for your Mac (`aarch64` for Apple silicon, `x64` for Intel), open it and drag Kubri into Applications. Kubri is not signed by Apple yet, so macOS asks before opening it the first time: open it once, then choose **Open Anyway** under System Settings → Privacy & Security.

**Windows:** run the `-setup.exe` or the `.msi`. If SmartScreen warns about an unknown app, choose **More info** → **Run anyway**.

**Linux:** install the `.deb` (Debian, Ubuntu) or the `.rpm` (Fedora, openSUSE), or run the `.AppImage` on any distribution after making it executable.

**Browser:** run the Docker image `ghcr.io/snaketech-tu/kubri`, as described in [Running Kubri in the browser](https://github.com/snaketech-tu/kubri/blob/main/docs/WEB.md).
