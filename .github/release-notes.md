## What's new

**Use Kubri from your phone (preview).** **Remote access…** in the desktop app makes the Kubri on your computer reachable from your phone through Tailscale, only for your own devices. You approve each phone at the computer with what it may do, it signs in with a passkey, and it confirms every change, every shell and showing the values of Secrets with the passkey again. It never uses your computer itself. See [Remote access](https://github.com/snaketech-tu/kubri/blob/main/docs/REMOTE.md).

- **Remote access over the internet** through Tailscale Funnel, for a phone without Tailscale, is experimental and stays off until you turn it on under **Settings → Experimental**.
- Kubri fits on a phone and opens like an app from the home screen.
- The update dialog shows what changed in every version since the one you run.
- Updated dependencies, among them rustls and Tauri 2.13.

The full list is in the [changelog](https://github.com/snaketech-tu/kubri/blob/main/CHANGELOG.md).

## Install

**macOS:** download the `.dmg` for your Mac (`aarch64` for Apple silicon, `x64` for Intel), open it and drag Kubri into Applications. Kubri is not signed by Apple yet, so macOS asks before opening it the first time: open it once, then choose **Open Anyway** under System Settings → Privacy & Security.

**Windows:** run the `-setup.exe` or the `.msi`. If SmartScreen warns about an unknown app, choose **More info** → **Run anyway**.

**Linux:** install the `.deb` (Debian, Ubuntu) or the `.rpm` (Fedora, openSUSE), or run the `.AppImage` on any distribution after making it executable.

**Browser:** run the Docker image `ghcr.io/snaketech-tu/kubri`, as described in [Running Kubri in the browser](https://github.com/snaketech-tu/kubri/blob/main/docs/WEB.md).
