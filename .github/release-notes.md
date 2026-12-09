## What's new

This update makes Kubri easier to use on a phone and quicker to read on any screen.

- Bigger buttons and text on touch screens, and a menu panel with the light/dark switch on phones.
- Lists show more rows and draw them at once; numbers line up on the right, and one box marks every row.
- Long logs stay fast, with their state and tools in one toolbar.
- The read-only switch is calm when read-only is on, orange when changes are allowed and red on production.
- Messages can be closed and no longer cover buttons.
- Better keyboard and screen-reader support in the command palette, help and the context switcher.

The full list is in the [changelog](https://github.com/snaketech-tu/kubri/blob/main/CHANGELOG.md).

## Install

**macOS:** download the `.dmg` for your Mac (`aarch64` for Apple silicon, `x64` for Intel), open it and drag Kubri into Applications. Kubri is not signed by Apple yet, so macOS asks before opening it the first time: open it once, then choose **Open Anyway** under System Settings → Privacy & Security.

**Windows:** run the `-setup.exe` or the `.msi`. If SmartScreen warns about an unknown app, choose **More info** → **Run anyway**.

**Linux:** install the `.deb` (Debian, Ubuntu) or the `.rpm` (Fedora, openSUSE), or run the `.AppImage` on any distribution after making it executable.

**Browser:** run the Docker image `ghcr.io/snaketech-tu/kubri`, as described in [Running Kubri in the browser](https://github.com/snaketech-tu/kubri/blob/main/docs/WEB.md).
