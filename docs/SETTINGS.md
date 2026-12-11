# Settings and guard rails

Kubri keeps its own settings in one file. The kubeconfig and the k9s configuration are never written to. Open them with **Settings** in the sidebar, `:settings` in the command palette, or the context settings button beside the context switcher, which holds the settings of the connected context and links to all of them.

Settings has a few pages, listed on the left with the sections of the open one below it (in a narrow window, the pages are a row at the top). Kubri opens the page you had open last, or the one a link or command points to:

| Page | Holds |
| --- | --- |
| General | Appearance and language, On start, Recent contexts, Terminal, Updates |
| Contexts and changes | Contexts with their guard rails, Dry-run diffs, What changed |
| AI | [Explain](EXPLAIN.md) and [AI agents](AGENTS.md) |
| Remote access | [Remote access](REMOTE.md), and whether it may go over the internet. Only where Kubri offers it |
| k9s and views | Views, and the k9s files, skin, hotkeys, plugins and aliases. **Reload k9s files** is here |

Commands open a page at a section, such as `:appearance`, `:explain`, `:agents`, `:views` or `:k9s`, `:skins`, `:hotkeys`, `:plugins` and `:aliases`.

## Where the file is

| System | Path |
| --- | --- |
| Linux | `$XDG_CONFIG_HOME/kubri/settings.json`, usually `~/.config/kubri/settings.json` |
| macOS | `~/Library/Application Support/kubri/settings.json` |
| Windows | `%LOCALAPPDATA%\kubri\settings.json` |

Grafana tokens are kept apart, in `grafana-tokens.json` in the same folder, which only you can read, so `settings.json` holds no secret. `KUBRI_CONFIG_DIR` puts both in another folder, which is useful for the Docker image: mount a volume there to keep the settings. If the file cannot be read, Kubri says so in a banner and does not overwrite it.

## Per context

| Setting | What it does |
| --- | --- |
| Display name | Shown instead of the context's name in the switcher, the header and the status bar. |
| Label | A word such as `Staging` beside the name. Kubri never guesses it from the name. |
| Color | Tints the header and marks the context in the switcher. |
| Production | Shows a red stripe over the header and a Production badge beside the context name, and dangerous actions, such as deleting, draining or uninstalling a Helm release, ask you to type the object's name (or the context's, for bulk actions) first. |
| Production namespaces | For a context that is not production as a whole: these namespaces get the same care. While one is picked, a red stripe and a Production badge beside the namespace show it, dangerous actions on objects in them ask you to type the name, Helm and Create say so, and AI agents never change anything there. See [Production namespaces](#production-namespaces). |
| Read-only | Kubri never changes this cluster until you turn it off. |
| Locked | Starts read-only. **Unlock** in the header allows changes for 15 minutes, then the context locks again. |
| Namespace | The namespace shown after connecting, instead of all namespaces. |
| AI agents may change it | Agents connected over MCP may scale, restart, set images and delete here, each change allowed by you in Kubri. Never on production contexts. See [AI agents](AGENTS.md). |
| Integrations | Where Prometheus, Grafana and Loki are, when Kubri should not find them itself, a Grafana token, and the Loki data source in Grafana for logs in Explore (`grafanaLogs`, its name or UID). Set on the Integrations page. Grafana dashboards Kubri cannot list (`dashboards`) and fixed values for their variables (`grafanaVariables`) are set in the **Grafana…** dialog. See [Integrations](INTEGRATIONS.md). |

Read-only and locked contexts are enforced in the core, not only hidden in the interface, so plugins and the API refuse changes too. Pressing the key of a change there, such as <kbd>e</kbd> or <kbd>Ctrl</kbd>+<kbd>D</kbd>, says why it is not available instead of doing nothing. Starting Kubri with `--read-only` (or `KUBRI_READ_ONLY=true`) and `readOnly` in the k9s configuration still apply on top.

## Production namespaces

In a context that is not production as a whole, single namespaces can be. You never have to type their names:

- **In the Namespaces list**, the **Production** column has a shield in every row. Click it to mark the namespace, or click it again to unmark it. With several rows marked, **Mark as production** in the action bar marks them all.
- **In the namespace picker**, point at a namespace and click its shield, or press <kbd>Shift</kbd>+<kbd>Enter</kbd>. A red shield means production.
- **In the context settings**, tick the namespaces in the list.

Rules also cover namespaces made later. Add them in the context settings:

| Rule | Example | Marks |
| --- | --- | --- |
| Name pattern | `*-prod`, `prod-*` | Namespaces whose names match. `*` stands for any text. |
| Label | `env=production` | Namespaces with these labels. A rule can need several, joined by commas, and also takes `key!=value`, `key` and `!key`. |

The settings show which namespaces the rules match now. A namespace a rule marks shows the rule in the list and the picker, and is changed in the rules, not one by one.

When namespaces look like production, by a word such as `prod` or `live` in their name or a label such as `env=production`, the Namespaces list asks once whether to mark them or keep the rule that found them. Kubri never marks a namespace by itself. **Do not ask again** hides the question for that context.

AI agents are kept out of every namespace these rules mark. Kubri's core reads a namespace's labels before an agent changes something there, and treats it as production when it may not read them.

## Permissions

Kubri asks the cluster which actions you may run, with the same `SelfSubjectAccessReview` that `kubectl auth can-i` uses. Actions you may not run stay visible but are marked. Choosing one says which permission is missing, such as `delete` on `pods` in `shop`, shows a Role and RoleBinding that would grant it to send to an admin, and **Who may do this?** opens the Access view filtered to that permission. When you may not list all namespaces, lists show the namespaces you may read instead of failing.

## Dry-run diffs

Before a change, Kubri asks the API server to run it as a dry run (`dryRun=All`) and shows what would change, without status, `managedFields` and `resourceVersion`, like `kubectl diff`. YAML edits always show the diff. **Dry-run diffs** under Settings decides it for setting images, labels and annotations (on by default), and for scaling and restarting (off by default).

Every action can also be copied as the `kubectl` command that does the same: in its dialog under **Same as kubectl**, or with **Copy as kubectl…** in the row menu.

## On start

Kubri starts in the context you used last, unless the kubeconfig's current context changed since. **Settings**, **On start** can make it always start in the kubeconfig's current context. This choice is kept per computer and browser, not in the settings file. See [Several clusters](CLUSTERS.md#starting-where-you-left-off).

## Recent contexts

`connections.keepRecent` (3 by default, 0 to 5) is how many contexts you switched away from stay connected in the background, so switching back is instant. See [Several clusters](CLUSTERS.md#switching-back-is-instant).

## Terminal

`terminal` sets up the [local terminal](TERMINAL.md): `shell` and `args` (empty for your login shell, or PowerShell on Windows; `wsl.exe` for WSL), `startDir` (empty for your home folder) `fontSize` (13, from 8 to 32) and `fontFamily` (installed fonts to use first, separated by commas, like `MesloLGS NF`; empty for Kubri's own).

## What changed

**What changed** under Settings turns recording changes off or on, and sets how many days they are kept (14) and how large `history.db` may grow (200 MB). See [CHANGES.md](CHANGES.md).

## Appearance

**Appearance** under Settings (`:appearance`) picks Kubri's own colors: as the system, light or dark, the same choice as the moon and sun button at the top. A k9s skin takes their place while it is on; picking light or dark there, or pressing the button, takes the skin off for that context. See [K9S.md](K9S.md#skins).

**Language** there picks English or German (Deutsch), or follows the system, which is the default. Kubri starts again in the language you pick. In German the words of Kubernetes stay English (Pod, Deployment, Namespace, Node and the other kinds), and so do the columns of the lists and what the cluster and its tools say themselves, such as event messages, conditions and the output of Helm. A text Kubri has no German for yet shows in English.

The desktop app zooms with <kbd>Ctrl +</kbd>, <kbd>Ctrl −</kbd> and <kbd>Ctrl 0</kbd> (<kbd>Cmd</kbd> on macOS), or with the zoom buttons there, from 67% to 200%, and opens at the same level next time. In the browser, its own zoom does the same. Kubri is laid out to work up to 200%: in a narrow window the resource list folds behind a button at the top, and in a short one the page scrolls so lists keep room for their rows.

**CPU and memory** there picks how amounts read: in cores and MiB or GiB (`0.25`, `512 MiB`), the default, or like kubectl (`250m`, `512Mi`). It applies to the lists, the overview and the Clusters page, and is kept in the app (or in the browser, for the web server). The CSV export and k9s plugins always get kubectl's units, and the fields where you type requests and limits take them too.

## Updates

When it starts, Kubri asks GitHub for its latest release (`api.github.com/repos/snaketech-tu/kubri/releases/latest`), at most every six hours, and shows **Kubri 1.0.1 is out** at the bottom when that release is newer than the one running. Then it also reads the release's changelog (`CHANGELOG.md` at its tag) from the same place. The notice opens a dialog with what changed in every version since the one running, and a link to the release page with its downloads; **×** hides it until the next release. The changes are only written in English. Nothing about you or your clusters is sent, only the requests themselves. **Tell me when a new release is out** under **Updates** in Settings (`:updates`) turns the check off; this choice is kept in the app (or in the browser, for the web server).

The desktop app can also update itself. When the new release is newer, it asks right after starting: The dialog lists what changed since your version. **Update and restart** downloads the package for this install from the release, checks its signature against the key built into Kubri, installs it and starts the new version. **Later** asks again at the next start (the notice at the bottom opens the same dialog until then), and **Skip this version** waits for the next release. Port-forwards, shells and log streams close when Kubri restarts.

**Channel** under **Updates** in the desktop app picks which versions it offers. **Stable**, the default, offers releases. **Beta** also offers the betas that come before a release, to try it early: Kubri then asks GitHub for its newest releases (`api.github.com/repos/snaketech-tu/kubri/releases`), betas included, and offers the newest one. A beta has a version like `1.16.0-beta.2` and comes before `1.16.0`. Going back to **Stable** keeps the beta you have until its release is out, which then comes as a normal update.

| Installed from | Updated by |
| --- | --- |
| `.AppImage` | Kubri, which replaces the AppImage file |
| `.deb`, `.rpm` | Kubri, which installs the new package with `dpkg` or `rpm`; your system asks for your password (pkexec) |
| `-setup.exe`, `.msi` | Kubri, which runs the new installer; it closes Kubri and opens the new version |
| `.dmg`, Homebrew | Kubri, which replaces `Kubri.app`; macOS asks for your password when the app's folder needs it |
| Flatpak, the AUR | Flatpak or your AUR helper; Kubri only shows what changed |

Releases from before the updater (1.0 and older) only show the notice: install the next release by hand once, and it updates itself from then on. If an update fails, the dialog says why and links the download page.

## The YAML editor

The editor loads the kind's schema from the API server (`/openapi/v3`), so it knows custom resources as well as built-in ones:

- **Field help** under the editor explains the field at the cursor, like `kubectl explain`: its type, its description and the fields it can hold. **Show** above the YAML turns it and the managed fields on or off.
- Typing a key offers the fields allowed there, required ones first. <kbd>Ctrl</kbd>+<kbd>Space</kbd> opens the list.
- Field names the schema does not know are underlined. Free-form parts, such as labels or the open parts of a custom resource, are left alone.

The keys work as in common code editors:

| Key | Does |
| --- | --- |
| <kbd>Ctrl</kbd>+<kbd>S</kbd> or <kbd>Ctrl</kbd>+<kbd>Enter</kbd> | Review the change and save |
| <kbd>Ctrl</kbd>+<kbd>F</kbd>, <kbd>Ctrl</kbd>+<kbd>H</kbd> | Find, replace; <kbd>F3</kbd> and <kbd>Shift</kbd>+<kbd>F3</kbd> go to the next and previous match |
| <kbd>Ctrl</kbd>+<kbd>G</kbd> | Go to a line |
| <kbd>Ctrl</kbd>+<kbd>D</kbd> | Delete the line |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>D</kbd> | Duplicate the line; <kbd>Alt</kbd>+<kbd>↑</kbd> <kbd>↓</kbd> move it |
| <kbd>Ctrl</kbd>+<kbd>/</kbd> | Comment or uncomment the line |
| <kbd>Alt</kbd>+<kbd>J</kbd> | Also select the next occurrence of the selection, for several cursors |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>L</kbd> | Select every occurrence |
| <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>↑</kbd> <kbd>↓</kbd>, <kbd>Ctrl</kbd>+click, <kbd>Alt</kbd>+drag | Another cursor above or below, where you click, or a block of them |
| <kbd>Esc</kbd> | Close the search, keep one cursor, then stop editing |

On macOS, <kbd>Cmd</kbd> takes the place of <kbd>Ctrl</kbd>. Brackets and quotes close as you type them, and the other places of the selected word are marked. In a list, <kbd>Ctrl</kbd>+<kbd>D</kbd> still deletes the object, as in k9s.

While you edit, Kubri checks the object on the server every 15 seconds. When someone else changes it, **Compare** shows their changes and yours. **Apply mine to theirs** then puts your changes on top of the latest version. Where you both changed the same field, yours win and the field is named. Nothing is saved until you review the result and save.
