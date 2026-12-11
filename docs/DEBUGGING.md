# Logs and debugging

From "this pod is broken" to the cause and a fix without leaving Kubri: logs you can filter by field, a workspace that keeps them open while you look elsewhere, debug containers and node shells, and a fix offered with each diagnosis.

## Logs

Press <kbd>l</kbd> on a pod, a workload or a Service, or <kbd>p</kbd> for the previous instance of a pod's container. A workload's log merges all its pods and containers, each in its own color. Pods that start during a rollout join the log, and a line across the log says when one joined or when a container's log ended. The **Pods** chips above the log hide or show one pod.

| What | How |
| --- | --- |
| Levels | Kubri recognizes the level of JSON lines (`level`, `severity`, `lvl`), logfmt lines (`level=warn`) and plain text (`ERROR`, `[warn]`, klog's `E1029`, stack traces). **All levels** keeps only lines at or above a level. |
| Search | <kbd>/</kbd>. Plain text, a `/regex/`, or field terms such as `level>=warn status>=500 path~/api`. Terms use `=`, `!=`, `>`, `>=`, `<`, `<=` and `~` (contains); numbers compare as numbers. `level`, `pod` and `container` work on every line, other names on the fields of JSON and logfmt lines, with dots for nested fields. |
| Matches | <kbd>n</kbd> and <kbd>N</kbd> (or <kbd>Enter</kbd> in the search) step through matches. Turn off **Only matches** to see every line with the matches highlighted. |
| Table | **Table** shows JSON and logfmt lines as columns: time, level, source and the most frequent fields. **Columns** picks others. The `{…}` button beside a line shows its fields pretty-printed. |
| Fold | Repeated lines show once with `× 312`, and stack traces fold under their first line; click to unfold. |
| Rate strip | Lines per time slot above the log, with errors and warnings in their colors. Click a bar to jump to that time. |
| Range | <kbd>0</kbd> to <kbd>6</kbd>: the last lines, all, or the last 1, 5, 15 or 30 minutes or hour. |
| Live | The badge at the start of the toolbar says whether the log is live, has ended or shows history; hover it for the details. |
| Copy and save | <kbd>c</kbd> copies and <kbd>Ctrl</kbd>+<kbd>S</kbd> saves exactly what is shown, folds and filters included. |
| Explain | <kbd>x</kbd> asks your model about the selected lines, or the last 200 shown. See [Explain](EXPLAIN.md). |

<kbd>t</kbd>, <kbd>w</kbd>, <kbd>s</kbd> and <kbd>m</kbd> switch timestamps, wrapping and autoscroll and draw a mark, as in k9s.

## The workspace

Logs and shells in the inspector stop when you open something else. A shell that stops ends in the container too, with what runs in it, as when you close a terminal window. To keep them, use **Move to the workspace** (the arrow at the top right of the inspector) or **Logs in workspace** and **Shell in workspace** in an object's menu. They open as tabs in a workspace below the page and keep running while you browse.

- Tabs: one per log or shell. Opening the same log again shows its tab; every shell gets its own. A middle click closes a tab.
- **Side by side** shows two tabs at once, such as two pods' logs or a log and a shell. The next tab you pick replaces the one you used last.
- Dock it **at the bottom** or **at the right**, and drag its edge (or focus the edge and use the arrow keys) to resize it. Kubri remembers both.
- **Minimize** leaves a task bar of tabs; what runs in them keeps running.
- The log keys work in the tab you clicked last; a click on the page gives them back to the list.
- Tabs belong to the context they were opened in, and close when you switch contexts.

## Debug containers and copies

**Debug…** (<kbd>Shift</kbd>+<kbd>D</kbd>) on a pod offers two ways in:

- **Debug container**: a container with your tools, `busybox` unless you pick another image, joins the pod like `kubectl debug -it --target`. It sees the processes of the container you pick, so it works for images without a shell, such as distroless ones. Kubri remembers the image. Debug containers stay in the pod until the pod is replaced.
- **Debug copy**: a copy of the pod in which the container runs `sleep infinity` instead of its command, with probes removed, for crash loops. The copy has no labels, so Services send it no traffic, and it stays until you delete it.

Either way the shell opens in the inspector. The likely-problem summary of a crash-looping pod offers **Debug copy…** directly.

## Node shell

**Node shell…** (<kbd>Shift</kbd>+<kbd>D</kbd> on a node) starts a privileged pod on the node that shares its processes, network and files, and opens a shell in them (with `nsenter`, or `chroot /host` where that is not allowed). Anything you do there acts on the node itself, which the dialog says before it starts. The pod is removed when the shell ends. Pick a namespace that allows privileged pods. Like all shells, it is not offered in read-only mode.

## Fixes from the likely problem

When something does not run, Kubri says why in one plain sentence, such as "cart never started: the image busybox:does-not-exist cannot be pulled", with Kubernetes' own reason beside it and the one action that helps most. The same card shows at the top of a failing pod, in place of the logs of a container that never started, and on an autoscaler that does not scale. **Show events** opens the object's events. In read-only mode only the events are offered.

| Problem | What Kubri offers |
| --- | --- |
| Crash loop | **Read previous logs**, the current logs, and a debug copy. |
| OOMKilled | **Raise memory limit…** on the Deployment, StatefulSet or DaemonSet that owns the pod, with a suggested limit and the change as a dry-run diff before it is applied. |
| Image pull errors | **Set image…** on the workload that owns the pod, and the image, its registry and the pull secrets, and whether each secret exists. |
| Missing Secret or ConfigMap | **Create Secret…** or **Create ConfigMap…** on the Create page, with the name and the keys the container reads. |
| Pending for CPU or memory | **Change CPU request…** or **Change memory request…** on the owning workload. **Why not each node?** lists per node what rules it out: not ready, cordoned, taints, the node selector, required node affinity, CPU, memory and the pod count. Pod affinity, topology spread and volumes are left to the scheduler's own message. |
| Autoscaler without metrics | What is missing: Kubernetes' metrics API, or a CPU or memory request on the pods, with **Change CPU request…** for the latter. |

The overview's **Needs attention** lists what fails right now, whether or not Kubernetes warned about it: workloads without their ready pods, pods that crash, ran out of memory, cannot pull their image or wait for a node, nodes that are not ready or short of resources, failed Jobs, and claims that lost their volume or that a pod waits for. A Job, or a pod of no workload, that failed more than a day ago is left out; a CronJob counts by its newest run, however old it is. Warnings of the last hour join the entry of what they are about, and warnings about something that is fine now come after. It uses the same plain headlines, such as "web keeps restarting", with one entry per workload: a Deployment's failing pods show once, under the Deployment's name, with how many pods are affected. Something that is only starting is left out for a few minutes, and a workload in the middle of a rollout while the rollout makes progress; its pods that crash or cannot pull their image show all the same. For a container that keeps restarting it shows the last log line of the run that ended, which often names the cause. The reasons Kubernetes gives are in the tooltip, and **Recent warnings** below lists the warnings as Kubernetes words them when you unfold it.

A Service whose pods do not get traffic gets a summary too: no pod matches its selector (with the pods that nearly match and the labels that differ), no matching pod is ready, or the pods lack a named target port.
