# Several clusters

Kubri connects to one context at a time, the one in the top bar. The pages here look at several of them.

## Starting where you left off

Kubri starts in the context you used last, on the page, kind and namespace you left there. It also remembers this for the ten contexts you used most recently, so switching to one you used yesterday lands where you were. Filters and the row under the cursor are not kept across restarts.

When the kubeconfig's current context changed since you last used Kubri, for example after `kubectl config use-context`, Kubri starts in that one instead, as it is the newer choice. Kubri never changes the kubeconfig itself, so kubectl in other terminals is not affected. A web address that names a context opens that context, and a k9s `defaultView` still wins over the remembered page.

When the context used last does not answer, the card says that Kubri started there and offers **Connect to** the kubeconfig's current context instead. To always start in the kubeconfig's current context, pick it under **Settings**, **On start**. Both are kept per computer and browser, in the app's own storage.

## Switching back is instant

When you switch to another context, Kubri keeps the one you left connected in the background, with the resource types and permissions it already found. Switching back then takes a quick check that the cluster still answers instead of a new connection. If the check fails, for example because a token expired, Kubri connects afresh and shows the error that gives. The resource types are looked up again right after a switch back, so a CRD installed meanwhile appears in the sidebar.

You also land where you left: the same page, kind, namespace, filter, row under the cursor and back and forward history. While a list reloads, it shows the rows it had when you left, dimmed and marked "updating…", and offers no actions on them until the cluster's own list arrives.

The context switcher (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd>) lists the previous context first, so <kbd>Enter</kbd> goes back to it, and marks kept contexts with a green dot. `:ctx -` in the command palette does the same, like `cd -`. `:ctx prod` switches to `prod`; `:ctx` alone opens Clusters, where you pick one.

While Kubri connects, the page you were on stays, dimmed, under a card with the time so far, the server's address, and **Cancel** (<kbd>Esc</kbd>), which keeps you where you were. Kubri gives up after 15 seconds. When a cluster does not answer, the card names the server and suggests checking the network or VPN, with **Try again** and **Check on the Clusters page**; for other failures, such as credentials the cluster turned down, it says what to try. The switcher shows contexts that failed lately, from connecting or from the Clusters page, such as "Unreachable, 2m ago". Opening it checks contexts not checked for five minutes, when there are at most 20.

Logs and shells in the workspace keep running when you switch. A tab from another context shows that context's name, in red for production, so a shell in production is not mistaken for one in staging. Tabs close only when their context is removed from the kubeconfig, or when you leave a snapshot.

Kubri keeps the 3 most recent contexts this way, each for up to 30 minutes after you left it. Set the number, from 0 (off) to 5, with `connections.keepRecent` in the [settings](SETTINGS.md). Nothing runs for a kept context: no lists, no recording of changes. When the kubeconfig is read again, a kept context whose context, cluster or user entry changed is dropped.

## Clusters

**Clusters** (`:fleet`, in the sidebar under Overview) shows every context in your kubeconfig on one page, without connecting Kubri to any of them:

- whether its API server answers, its version and how long it took
- nodes, pods and workloads (Deployments, StatefulSets and DaemonSets), healthy out of all
- how much of the nodes' CPU and memory the pods on them reserve, as `kubectl describe node` counts it: pods that still wait for a node do not count
- the name, color and label you gave the context in its settings, whether it is production, read-only or locked, whether Kubri is still connected to it (a green dot), how many port-forwards run in it, and, when Kubri reads more than one kubeconfig file, which file it comes from

Contexts are checked six at a time, each with its own ten-second limit, so a cluster that is down shows as **Unreachable** or **Timed out** without holding up the others. A cluster that turns the credentials down, or whose sign-in command fails, as with an expired token, shows **Sign-in needed** instead: signing in again with that command helps, not the network. While a round runs, the header counts the clusters checked so far, and **Cancel** stops it; clusters already being asked still answer, and the others say **Not checked**, with **Check now**. The page checks again every two minutes while it is open, with the connections it made the first time, so a context that signs in by running a command, like `aws`, does not run it at every check.

For a cluster behind a VPN or a sign-in that should not start on its own, choose **Check only when asked** in its menu or its settings. The page then leaves it out of every round and its card says **Not checked automatically**, with **Check now**. The context switcher does not check it either.

Your user needs `list` on nodes, pods and the workload kinds across the cluster to see the counts. When the context's settings name the namespaces to show, the card counts pods and workloads in those namespaces only, says so, and leaves out the CPU and memory meters, which only make sense for all pods on the nodes. When permissions prevent listing some or all kinds, the cluster shows as **Limited access** with a quiet expandable note listing what could not be read and a link to **Context settings…** when pods cannot be listed across the cluster, rather than flagging every cluster as a warning. Other listing failures, such as a timeout, still need a look. A pod that a workload or a Job left behind when it ended, such as an evicted pod that was replaced, does not count as failing: its workload or Job counts instead.

### Finding and sorting clusters

Above the cards, pills count the clusters by state: healthy, with limited access, need a look, with failing workloads, unreachable, need a sign-in and not checked. Click one to show only those clusters, and again to show all. The search field (<kbd>/</kbd>) finds clusters by name, display name, label or API server. **Sort by** puts them by name, problems first, production first, or by how much CPU or memory is reserved. **Group by label** puts clusters with the same label together. **Table** shows one row per cluster, with version, nodes, pods, workloads, CPU, memory and latency, for when there are many. The page remembers these choices.

The arrow keys (or <kbd>h</kbd> <kbd>j</kbd> <kbd>k</kbd> <kbd>l</kbd>) move between the clusters as they sit on the page, and <kbd>Enter</kbd> opens one. <kbd>↓</kbd> in the search field moves to the first cluster.

Each cluster has a menu (**⋯**, a right click, or <kbd>Shift</kbd>+<kbd>F10</kbd>): open its overview, its pods that need a look or its warning events (these connect Kubri to it first), check it again (<kbd>r</kbd>), open its settings (<kbd>e</kbd>), and check it only when asked or automatically again. Changing which namespaces it shows checks it again. On a remote device the settings are left out, and adding or removing contexts is left out there and on a Kubri shared by a team.

Clicking a cluster connects Kubri to it and opens its overview. The overview starts with what the card showed: the health line, the API server and version, ready nodes, pods and workloads, and how much CPU and memory pods request and use. The CPU and memory cards lead with what running pods reserve, because that decides whether a new pod finds room, and show the use measured right now below it. A legend under the bar names each part: what is reserved, what is still free for new pods, and the mark for what is in use right now. The cards always count the whole cluster, because a new pod may land on any node; with a namespace selected, the bar and the legend split what is reserved into that namespace and the other namespaces. When pods cannot start because they ask for more than is left, the card names them; click that line to open those pods. Once CPU or memory is three quarters reserved, **Top consumers** names the pods that use or reserve the most in the selected namespace, or the namespaces that reserve the most. **Active rollouts** lists the Deployments and StatefulSets whose pods are not all of the new version yet, and says when one is stuck. Clicking a count with problems, such as failing pods or a kind under Resource health with warnings, opens that list on its **Needs attention** tab, or on all rows when the list cannot tell which ones they are, as for CronJobs; **Ready workloads** opens the kind whose workloads fail. **Refresh** next to the time of the last update loads the overview again at once, also after it could not be loaded. Buttons for Grafana, Prometheus, Alertmanager, Loki and Argo CD, where the cluster has them, open them in your browser (see [Integrations](INTEGRATIONS.md#metrics)). When the context's settings limit Kubri to some namespaces, the overview counts only those. Resource health lists the kinds the cards do not already count, so it leaves out pods, nodes and ReplicaSets, which follow their Deployments. When Kubri cannot connect at start, the welcome screen has **See all clusters** to find one that works.

Below the overview, **Other contexts** shows up to eight of your other contexts with what Kubri last learned about them: healthy or how many pods fail, or that the API server did not answer, and when. A ring instead of a dot means it did not answer. Clicking one switches to it. The overview does not check them itself, since a check lists several kinds and may ask you to sign in: what shows comes from the Clusters page, the context switcher or connecting. **Check them** checks the contexts shown.

## How often Kubri asks the cluster

Lists, logs and the change history follow the cluster through watches, so the API server tells Kubri what changed instead of Kubri asking again. Pages that cannot watch ask on a timer:

| Page | How often |
| --- | --- |
| Overview | every 30 seconds; the trend from Prometheus every minute |
| Inspector (Overview, Events, YAML) | every 15 seconds |
| CPU and memory in lists | every 30 seconds |
| Topology | every 30 seconds |
| Helm releases | every 30 seconds |
| Clusters | every two minutes |

Nothing is asked while the window is minimized or the browser tab is in the background; the page asks once when you come back. After a change made in Kubri, such as scaling or a restart, open pages ask again right away.

## Adding clusters

**Add clusters…** on the Clusters page takes a kubeconfig dropped on it, chosen as a file or pasted, and lists its contexts. Pick the ones to add:

- Kubri keeps each one as its own file in `kubeconfigs` in Kubri's config folder, readable only by you. Your kubeconfig files are never changed.
- Each context gets a name you can change before adding it. When its name is already taken, or says nothing about the cluster, like `default`, Kubri offers one made from the file's name, or else from the server's address. So files that all name their context, cluster and user `default` can be added one after the other: `acme-office.yaml` becomes `acme-office`.
- Its cluster and user are renamed after the name it is added under, so a cluster or user called `default` in the new file cannot clash with one of the same name in yours or in another added context.
- Added contexts come after the files in `KUBECONFIG`, and Kubri hands the same list to helm and to k9s plugins, so they work there too.
- A context whose cluster or user is missing from the file, or that names a certificate or token file by a relative path cannot be added; the dialog says which. Contexts that sign in by running a command, like `aws` or `gke-gcloud-auth-plugin`, say so, since that command must be installed.
- In the browser, the command would run on the server and the files would be read there, for whoever added the context. So the server adds such contexts only when it allows the local terminal (`KUBRI_LOCAL_TERMINAL=true`, see [Running Kubri in the browser](WEB.md)). Otherwise put the file's content in the kubeconfig, as `certificate-authority-data`, `client-certificate-data`, `client-key-data` or `token`, or add the context to the server's own kubeconfig.

Added contexts have **Remove** on their card. Contexts from your own kubeconfig cannot be removed in Kubri.

## Loading kubeconfig files

**Kubeconfig files…** in the header of the Clusters page and at the bottom of the context switcher (or `:kubeconfig`) lists every file Kubri reads, with its contexts and whatever keeps a file from being read. In the desktop app, drop files on the dialog, or **Choose files…** to open the system's file dialog, or type a path such as `~/.kube/lab.yaml` and press **Load**:

- Kubri reads a loaded file where it is, every time it reads the kubeconfig. Changes to the file show up when you reload the context list, and certificate or token files it names by a relative path work.
- Loaded files stay loaded when Kubri starts again. They are kept as a list of paths in `kubeconfig-files.json` in Kubri's config folder; the files themselves are never changed.
- They come after the files in `KUBECONFIG`.
- Files often use the same names, such as when every file a company hands out names its context, cluster and user `default`. kubectl then uses only the first file's `default`. Kubri keeps them apart, in your own files as in loaded ones, and the dialog says what it did:
  - A context whose name an earlier file has for another server is named after its file: `default` in `acme-lab.yaml` is called `acme-lab`. When the file's name says nothing, like `config` or `kubeconfig (1).yaml`, it is named after the server's address. In a file with several contexts, it gets the file's name and its own, like `acme-lab-admin`.
  - A context whose cluster or user is named like a different one in an earlier file keeps its name, but uses the cluster and user of its own file. kubectl would use the earlier file's, and so reach another server or sign in as someone else.
  - A context whose name an earlier file has for the same server is listed once, as kubectl lists it, even with another namespace or user: it is the same cluster, and the settings kept under its name, such as production or locked, stay with it.
  - Nothing is stored: the names are worked out each time Kubri reads the files, so they stay the same as long as the files and their order do.
  - A context's settings, such as production, locked or read-only, note the cluster they were made for. When adding, removing or reordering files gives that context another name, it keeps its settings, and a context that takes over its old name does not get them. When Kubri cannot find the cluster the settings were made for, as when its address changed or its file is gone, the context with that name keeps them, except the Grafana token and the permission for AI agents to change it. A change is then kept apart, for that context only, and the cluster they were made for finds its own settings when it is back. Only when a context gets another name and its cluster another address at the same time do its settings have to be set again. If you are connected to a context whose name becomes another cluster's, Kubri disconnects.
  - Under **Same name in several files**, the dialog lists every context that shares a name, the one that kept it as well as those named after their files, each with a field for its display name. A display name is saved when you press Enter or leave the field, and **Saved** shows next to it. Kubri shows the display name in place of the context's name, as the **Display name** in the context's settings does (see [Settings](SETTINGS.md)). kubectl, helm, k9s plugins and AI agents keep using the names.
  - The same goes for contexts added in Kubri: when your kubeconfig later gets another context of the same name, the added one gets a name of its own in the same way, and the dialog lists its file as added in Kubri. **Remove** on its card removes the added one.
- helm and k9s plugins get them in `KUBECONFIG` too. A file that Kubri reads differently from kubectl is passed to them as Kubri reads it, as a copy in `kubeconfigs-for-tools` in Kubri's config folder, readable only by you, so they see the same names. Each copy keeps its name while other files come and go, and is removed once it is no longer needed. When a copy cannot be written, its file is left out rather than passed as kubectl reads it, which could reach another server. kubectl outside Kubri still reads the files its own way, so in the desktop app **Copy as kubectl** and **Same as kubectl** add `--kubeconfig` for such a context, and for one from a file chosen or added in Kubri: a file in `kubeconfigs-for-kubectl` in Kubri's config folder, readable only by you, with just that context, its cluster and its user, so the command reaches the same cluster. Such a file is removed once no Kubri has handed it out for 30 days. In the browser, and on a device using remote access, those files are not on your computer, so the commands stay as they are and say to check which cluster they reach.
- **Remove** stops reading a loaded file. Your own files, from `KUBECONFIG` or `~/.kube/config`, are listed but stay.

With no kubeconfig at all, or one without contexts, the start page says so and offers **Load kubeconfig file…**, or a cluster of your own or the demo (see [No cluster yet](#no-cluster-yet)). When connecting to a context fails, it says what to try for the usual causes, such as a server that does not answer or credentials the cluster turned down. In the browser, Kubri cannot open files on the server for you; use **Add contexts from a file…** in the same dialog, which copies the contexts as described above.

### Example: many kubeconfig files spread over `~/.kube`

Say every team or tool leaves its own file somewhere under `~/.kube`:

```text
~/.kube/
├── config                      # your own contexts
├── clusters/prod/eks.yaml      # names ca.crt next to it
├── clusters/prod/ca.crt
├── kind/kind-config
├── teams/shop/dev.yml
├── cache/ …                    # kubectl's caches, not kubeconfigs
└── kubectx                     # some other tool's file
```

To have all of them in Kubri, and in kubectl, helm and k9s too, put them in `KUBECONFIG`. On Linux and macOS, this shell function lists every file under a folder that is a kubeconfig, with `config` first, so its contexts and its current context win:

```sh
# Every kubeconfig under ~/.kube, as a KUBECONFIG list. The paths start with $1.
kubeconfigs() (
  cd ~/.kube &&
  { echo config; grep -rl --exclude-dir=cache --exclude-dir=http-cache '^kind: Config' . | sed 's|^\./||' | sort; } |
    awk '!seen[$0]++' | sed "s|^|$1/|" | paste -sd: -
)
export KUBECONFIG="$(kubeconfigs "$HOME/.kube")"
```

For the example above that gives `~/.kube/config:~/.kube/clusters/prod/eks.yaml:~/.kube/kind/kind-config:~/.kube/teams/shop/dev.yml`, with your home folder spelled out.

- Put both in `~/.bashrc` or `~/.zshrc`. The desktop app reads the environment of your login shell when it starts, so it gets the list even when started from the menu or dock, and a new file shows up the next time Kubri starts.
- A file counts when it has a line `kind: Config`, as every file kubectl writes does. The caches and other tools' files are left out. Load a file without that line with **Choose files…**.
- When two files have a context of the same name, the later one is named after its file, unless both reach the same server (see [Loading kubeconfig files](#loading-kubeconfig-files)). **Kubeconfig files…** says which ones that are.
- A file that is not valid YAML stops kubectl and Kubri from reading the whole list. **Kubeconfig files…** says which file it is.
- Paths in a file relative to it, such as `certificate-authority: ca.crt`, keep working, since every file is read where it is.

Without the shell, the same works with **Choose files…** in **Kubeconfig files…**: select several files of a folder at once, then do the same for the next folder. Kubri remembers them, but a new file has to be loaded too.

In the browser, [kubri-server in Docker](WEB.md#many-kubeconfig-files-in-docker) can mount the whole folder and finds the files in it by itself, without the function.

## No cluster yet

Without a kubeconfig Kubri can use, the start page offers these ways on:

- **Load kubeconfig file…** in the desktop app, or **Add contexts from a file…** in the browser, as described above.
- **Start a cluster…** makes a small Kubernetes cluster on this computer with [kind](https://kind.sigs.k8s.io/) or [k3d](https://k3d.io/), whichever is installed. Both run the cluster in Docker containers, so Docker has to be running. Kubri runs `kind create cluster --name kubri --wait 2m` or `k3d cluster create kubri --wait`, shows its output as it goes, and connects to the new context, `kind-kubri` or `k3d-kubri`, once it is ready. The tool adds the context to your kubeconfig. To remove the cluster again, run `kind delete cluster --name kubri` or `k3d cluster delete kubri`. In the browser this is offered only when the server allows the local terminal, as the cluster would run on the server. The Clusters page has **Start a cluster…** in its header too.
- **Open the demo** opens a snapshot of a small shop that comes with Kubri: Deployments, a StatefulSet, a CronJob, an Ingress, a Helm release, a pod in a crash loop, one that cannot pull its image, logs and events. Like every [snapshot](SNAPSHOTS.md), it is read-only.
- **Try again** reads the kubeconfig files again, for when you made one meanwhile.

The demo also runs in the browser, with nothing to install: [kubri.snaketech.eu/demo](https://kubri.snaketech.eu/demo/).

## Limiting namespaces

In a context's settings (**Settings**, **Contexts and changes**), **Only these namespaces** takes a list such as `shop, payments`, and **Or namespaces labeled** a label selector such as `team=shop`. The namespace picker then offers only those, and lists across all namespaces show only them, with one watch per namespace. That also suits users who may list only some namespaces. A namespace you pick or type yourself still opens.

## Search

**Search** (`:search`, also `:find`) finds objects by name, label and field, in the connected context or in several. Type part of a name and narrow it down:

| Part | Means |
| --- | --- |
| `web` | the name contains `web`; exact names come first, then names that start with it |
| `/^api-\d+$/` | the name matches a regular expression, ignoring case |
| `kind:deploy,svc` | these kinds, named as in the palette; `kind:all` every kind you may list |
| `ns:shop` or `-n shop` | one namespace |
| `-l app=web` or `label:app=web` | a label selector |
| `status.phase!=Running` | a field compared with `=`, `!=`, `~` (contains), `!~`, `>`, `<`, `>=` or `<=`; numbers compare as numbers |
| `ctx:*` or `ctx:prod,staging` | every context, or some; without it only the connected one |

Without `kind:` Kubri searches the kinds people look for by name: workloads, pods, Services, Ingresses, ConfigMaps, Secrets, volume claims, ServiceAccounts, nodes, namespaces and HTTPRoutes. A context limited to some namespaces is searched in those. Lists that fail, such as a context that is down, are named above the results and do not hold up the others. Up to 300 objects are shown.

Clicking a result opens it, connecting to its context first when it is another one. **Save search** puts the search in the sidebar under Search, kept in Kubri's settings file.

The palette (`:` or `Ctrl K`) also finds objects: it offers the objects opened lately, in any context, and while you type a word of three letters or more it looks for objects in the connected context whose name has it. **search …** at the end of the list opens the search page with what you typed.

## Compare

**Compare…** in an object's menu puts it beside the same object in another context or namespace, by default the next context with the same namespace and name. It shows the containers whose images differ, then the differences as a diff, for example a Deployment in staging and in production.

What each copy keeps of its own is left out: the namespace, `uid`, `resourceVersion`, `generation`, timestamps, managed fields, `last-applied-configuration`, the Deployment revision and the restart stamp of `kubectl rollout restart`. **Include status** compares the status too.

Kubri reads the other object with the other context's credentials. The connection is kept for five minutes, so comparing again is quick.
