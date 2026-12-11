# Creating and changing

Everything `kubectl apply` and `helm upgrade` do, each with a preview of what will change first. This page also covers the parts of lists you can change: columns, copying and changing many objects at once, and port-forwards that stay.

## Create

Open **Create** in the sidebar, or type `:new` in the palette (`:create` and `:apply` work too). The editor takes YAML from any of these sources:

- **Add**: a template for a common kind (Deployment, Service, ConfigMap, Secret, Job, CronJob, Ingress, StatefulSet, DaemonSet, Pod, PersistentVolumeClaim, ServiceAccount, Namespace). For any other kind, including custom resources, Kubri builds a skeleton from the cluster's schema with the fields it requires. A Service or Ingress added after a workload already points at that workload.
- **Open files**, **From URL** and **Paste**. A GitHub page of a YAML file loads as the raw file. Kubri reads no address where clouds hand out the credentials of the machine it runs on, such as `169.254.169.254`.
- Short forms in the palette, like `kubectl create`:

  ```
  :new deploy web --image nginx:1.27 --replicas 3
  :new svc nodeport web --tcp 80:8080
  :new cm settings --from-literal mode=fast
  :new secret generic db --from-literal password=s3cret
  :new cronjob nightly --image busybox --schedule "0 3 * * *" -- sh -c date
  ```

Separate several objects with `---`. **Namespace** applies to objects that name no namespace.

**Review** (<kbd>Ctrl</kbd>+<kbd>S</kbd>) runs a server-side dry run of every object and shows what the API server would store: what it creates, how what it changes would differ, and what fails and why. **Apply** then runs it for real, like `kubectl apply --server-side`, with Kubri as the field manager. Objects go in dependency order: namespaces, CRDs, config and RBAC before the workloads that use them. A CRD and its custom resources can go in one batch, because Kubri waits for the new kind to be served before the resources that use it.

### Guided forms

When the editor holds one Deployment, Service, Job, CronJob, ConfigMap or Secret, a form beside it edits the common fields: name, image, command, ports, replicas, requests and limits, schedule, selector, data. The form writes the same YAML the editor shows, and your edits in the YAML show in the form. Renaming a workload also renames its `app` label and container, so the selector keeps matching.

### Clone

**Clone to…** in an object's menu opens Create with a copy of it. Kubri strips the fields the cluster assigned (status, uid, resource version, managed fields, owner references, cluster IPs, node ports and similar). Choose the **Context** and **Namespace** to create it in, rename it if you like, and review. A production context shows a note, and a read-only one refuses.

## Helm

The Helm view (`:helm`) lists releases from the records Helm keeps in the cluster. Changes go through the `helm` command, which the desktop app finds on `PATH` and the Docker image includes.

| What | How |
| --- | --- |
| Install | **Install chart** (<kbd>i</kbd>). Search Artifact Hub, or give a chart by name with its repository URL, as `repo/chart` for a repository helm knows, or as `oci://registry/path/chart`. **Default values** loads the chart's values into the editor. Review renders the chart against the cluster (`--dry-run=server`) and lists every object it would create. |
| Upgrade | **Upgrade** (<kbd>u</kbd>) on a release. Edit its values and keep the chart it runs, or pick another chart or version. The review shows how the values and each rendered object would change. When the chart stays the same, Kubri takes it from the release record and fetches its subcharts again; if that fails, as at a registry's rate limit, give the chart under **Another chart or version**. |
| Compare | The **Compare** tab (<kbd>c</kbd>) shows the values and each object that differ between two revisions. The rollback dialog shows the same comparison before you confirm. |
| Drift | The **Drift** tab (<kbd>x</kbd>) dry-runs the deployed manifest against the cluster, like `kubectl diff --server-side`, and shows which objects were changed or deleted by hand. An upgrade or rollback puts them back. Fields that someone added to an object without touching the release's own fields do not show. |
| Roll back, uninstall | <kbd>r</kbd> and <kbd>Ctrl</kbd>+<kbd>D</kbd>, as before. |

## Lists

### Columns

**Columns** above a list chooses its columns for that kind: hide or show any, including those of the wide view, and move them up or down. **Add a column** takes a name and a JSONPath, like `kubectl get -o custom-columns`:

| Path | Shows |
| --- | --- |
| `.spec.nodeName` | a field |
| `.spec.template.spec.containers[*].image` | every container's image, separated by commas |
| `.status.conditions[0].type` | one element of a list (`[-1]` for the last) |
| `.metadata.labels['app.kubernetes.io/name']` | a key with dots, also written `.metadata.labels.app\.kubernetes\.io/name` |
| `.status.conditions[?(@.type=="Ready")].status` | the elements of a list whose field is (`==`) or is not (`!=`) a value |

Other filters and recursive descent (`..`) are not supported. The choices are kept per kind in Kubri's settings file, so they survive a restart and apply in the desktop app and the browser alike. **Reset** goes back to the kind's [view](VIEWS.md) if it has one, otherwise to the server's columns.

When a list has more columns than fit the window, Kubri leaves out the least important ones first, such as percentages, ages and restarts, and always keeps the name and status. Long names are cut to leave room for the rest. The footer says which columns it left out. **All columns** (<kbd>w</kbd>) shows every column and lets the list scroll sideways, with the name staying in place.

An empty list of a kind you may create offers **Create** right there, and an empty Helm page offers **Install chart**. Kinds without a state, such as Secrets and ConfigMaps, have no **Needs attention** tab.

### Copy and change many

- Right-click a cell to copy its value, or the whole column as the list shows it.
- Mark rows with <kbd>Space</kbd> (or <kbd>Ctrl</kbd>+<kbd>Space</kbd> for a range) to copy their names, **Scale** (<kbd>s</kbd>) them all to the same count, **Restart** (<kbd>r</kbd>) them all, or delete them.

## Requests and limits

**Requests & limits…** (<kbd>Shift</kbd>+<kbd>Q</kbd>, in the menus of Deployments, StatefulSets, DaemonSets and their pods) shows the CPU and memory requests and limits of every container of the workload in one dialog. On a pod it opens the workload that owns it.

- <kbd>↑</kbd> and <kbd>↓</kbd> in a field step through common sizes, such as 100m, 150m, 200m or 128Mi, 192Mi, 256Mi. You can also type any amount Kubernetes takes.
- An emptied field removes the value. A container without a request gets its limit as the request, as in Kubernetes.
- Below the fields, the dialog shows the room on the nodes the pods may run on: what other pods request there, what these pods request now and with the new values, and how many pods of the new size fit. It warns when a pod fits on no node, when fewer pods fit than the workload runs, when the nodes would be more than 90% requested, when a new pod only fits once an old one is gone, and when a quota of the namespace would be exceeded. The warnings do not stop you, for example when you add nodes next.
- Setting the values patches all containers at once, after the diff of the dry run, and replaces the pods with a rolling update.

## Port-forwards that stay

- **Start a port-forward…** on the port-forwards page (<kbd>Shift</kbd>+<kbd>F</kbd> there) asks for the namespace, then a deployment, StatefulSet, DaemonSet, service or pod in it, and the ports. The local port comes first and takes the focus once the target is chosen. The list of a kind does the same with <kbd>Shift</kbd>+<kbd>F</kbd> on the selected row.
- A forward to a Service or workload uses its newest ready pod. Kubri watches the pods, and the forward moves to another as soon as its pod goes away, starts shutting down or is no longer ready, as in a restart or rollout. The row says when it moved, and from which pod. A forward straight to a pod keeps using that pod's name.
- A forward to a Service or workload with no ready pod, such as one scaled to zero, still starts: its local port is open, the row says it is waiting for a ready pod, and connections wait up to 30 seconds for one.
- **Reconnect** (<kbd>r</kbd>) moves a forward to a Service or workload to the newest ready pod now. Click the target to see its details, or the pod (<kbd>l</kbd>) to see its logs. **Stop all** stops every running forward, of every context.
- **Favorite** (<kbd>s</kbd> on the port-forwards page, or **Keep as a favorite** when you start one) keeps a forward in its context's settings, on the same local port.
- The favorites of the connected context are listed under **Port-forwards** in the sidebar, in groups you open and close. **Favorites** above them folds the whole list away and shows how many of them run, such as `1/3`. Click one to start it, and click it again to stop it. A filled dot means it is running.
- A favorite can have a name, such as "Shop database", which the sidebar and the port-forwards page show instead of the target. Type it when you keep the forward, or use **Rename** on the port-forwards page later. An empty name shows the target again.
- The port-forwards page lists the favorites too, to start, stop or remove them. **Edit…** opens the port-forward dialog for a favorite, to change its namespace, target, ports, address or name. A favorite that runs starts again with the new settings. With **Start on connect**, Kubri starts a favorite each time it connects to its context. Favorites kept before Kubri 1.9 start on connect; new ones do not until you turn it on.
- <kbd>o</kbd> opens a forward in the browser, and <kbd>c</kbd> copies its URL. Kubri tells from the port what it speaks: its `appProtocol`, its name (such as `https` or `http-metrics`) and its number. 443 and 8443 open with `https://`; Postgres, MySQL, Redis, MongoDB and RabbitMQ ports copy a connection string such as `postgres://127.0.0.1:5432`; gRPC, Kafka and other ports Kubri does not know copy `host:port`. Only HTTP and HTTPS open in the browser.
- **Edit…** on a favorite can also set what it opens as, such as `https`, and a path to open after the address, such as `/swagger` or `/admin`.
- The local port you chose last for a port of a target is remembered in this browser or app, per context, and the port-forward dialog suggests it the next time, also for forwards that are not favorites.
- The **Describe** tab of a pod, workload or Service lists the ports it declares. **Port-forward** next to a port starts a forward at once, on the port used last time when it is free. A forward that runs shows its address, which opens or copies it, and **Stop**.
- In lists, two small arrows next to a name mark an object a forward runs to. The status bar at the bottom shows how many forwards run; it turns amber when some have an error and red when all have one. Click it to open the port-forwards page.
- In the command palette (<kbd>Ctrl</kbd>+<kbd>K</kbd>), type the name of a favorite to start or stop it, or to open it while it runs.
- Quiet connections stay open: Kubri pings the cluster every 20 seconds, so load balancers and proxies in front of the API server do not drop them as idle.
- A client that stops sending after its request, as some HTTP and database clients do, still gets the whole answer. The cluster's port-forward cannot tell the pod that the client is done, so Kubri keeps the connection until the pod closes it, or until the pod has sent nothing for 15 seconds.
- A client that connects and leaves without sending anything, such as a check whether the port is open, frees the pod's connection after a second. When the pod resets a connection whose client has already left, as MariaDB does with one that never signed in, that is not shown as an error.
- With the address `localhost`, a forward listens on both 127.0.0.1 and ::1, like kubectl, so clients reach it whichever one they try.
- Each row shows its pod, with a dot that says whether the pod is ready, the connections open now and since the start, and the bytes sent to the pod and received from it. It says how its last connection ended: closed by the pod, closed by the client, or the error, in red. Click a long error to read all of it.
- Favorites that start on connect start a few at a time. When several cannot start, the first three say why and the rest are counted.

### Many favorites at once

For many services, there is no need to add each favorite by hand. Each way below opens a list to review before anything is kept:

- **Keep as port-forward favorites…** in the menu of a Service, workload or pod, or **Keep N as port-forward favorites…** for several marked rows (<kbd>Space</kbd> marks a row, <kbd>Ctrl</kbd>+<kbd>A</kbd> all of them): one favorite for each TCP port they declare.
- **Keep its Services as favorites…** in the menu of a namespace.
- **Add favorites…** on the port-forwards page: paste `kubectl port-forward` commands or the script you start them with, or choose a favorites file. Other lines of a script are skipped. The same dialog can take every Service of a namespace, also only those with labels such as `tier=backend`. It leaves out ports for metrics, profiling, debugging and health checks (named like `metrics`, `prometheus`, `pprof`, `debug`, `health` or `admin`) unless you turn on **Include metrics, debug and health ports**, and **Only ports named** keeps just the ports you name, such as `http, grpc`.
- **Import N forwards suggested by the cluster** on the port-forwards page: Deployments, StatefulSets and DaemonSets whose pod template has the k9s annotation `k9scli.io/port-forwards`, in the namespaces the context shows, and not favorites yet. Kubri looks for them once per context while the page is open.

The list shows each target, its port and the local port. Kubri checks that the target and its port exist, and chooses the local ports that are not given: the same port as the target if it is free and needs no admin rights, else the target's port plus 10000 (80 becomes 10080), else a port from 20000 to 29999 made from the namespace, target and port. That port is the same on every computer, whatever order the favorites come in, so a team gets the same ports; if it is taken, Kubri takes the next free one. It leaves out ports that other favorites or other programs use now. Change any local port in the list before you keep them. Two favorites on one port cannot be kept; one that something else listens on now is marked, but can be kept. With **Start them now**, they start right away.

**Export favorites** on the port-forwards page saves the favorites of the context as a file. Put it in your team's repository, and others can import it with **Import favorites…**. The file looks like this; only `target` and `port` are needed:

```yaml
forwards:
  - name: Shop API          # shown instead of the target
    namespace: shop         # the context's namespace when left out
    target: service/api     # or deployment/, statefulset/, daemonset/, pod/
    port: 80                # the port of the target, or its name
    localPort: 8081         # chosen by Kubri when left out
    address: 127.0.0.1      # localhost or an IP; Kubri refuses anything else
    startOnConnect: false
    group: Checkout flow    # the group it is in
    env: ORDERS             # its environment variables: ORDERS_URL, ORDERS_HOST, ORDERS_PORT
    scheme: https           # what it opens as: http, https, postgres, mysql, redis, mongodb, amqp, or tcp for host:port
    path: /admin            # opened after the address
```

**Import favorites…** keeps the favorites in step with a file, so a team can keep the file in git and import it again when it changes. Nothing changes until you apply. The dialog says how many favorites the file adds, changes, leaves as they are and no longer has, and lists them under **New**, **Changed** (with each change, such as a new local port or group), **Unchanged** (folded) and **No longer in the file**, each with a checkbox. Favorites the file no longer has are checked to be removed only if they are in a group the file has; check others to remove them too. A local port, `startOnConnect`, `scheme` or `path` the file leaves out stays as it is. **Add favorites…** takes a favorites file the same way, dropped or pasted.

### Groups

A group is a name for favorites you start together, such as "Checkout flow". **Group…** next to a favorite puts it in a group, or in none, and names its environment variables. Favorites in no group are listed by namespace.

- Each group, and each namespace, has **Start all**, **Stop all** and **Start on connect** for all its favorites. Click its name to fold it.
- **⋯** next to a group has **Rename group**, **Copy to another context…** and the ways to copy its addresses. The one next to **Favorites in …** does the same for all favorites.
- **Copy to another context…** copies the favorites to another context, such as from dev to staging, with the same local ports, names and groups. Favorites the other context has already stay as they are, and Kubri says which ones it left out because another favorite there uses their local port. Favorites that start on connect do so in the other context too, except in a production context, where the copies do not start on connect until you turn it on.
- **Copy as .env**, **Copy as JSON** and **Copy as shell exports** copy the addresses as environment variables, such as `ORDERS_URL=http://127.0.0.1:20001` with `ORDERS_HOST` and `ORDERS_PORT`. The URL is the one the forward opens, such as `postgres://127.0.0.1:5432` or one with the favorite's path, and just `host:port` for a port Kubri does not know. The name comes from the favorite's variable name, or else from its target. **Copy as…** at the top of the page does the same for the port-forwards that run now.
- When two favorites share a local port, only one of them can run at a time; the page says which.
- The filter at the top of the page (<kbd>/</kbd>) narrows the running port-forwards and the favorites by name, group, target, namespace or port.

The sidebar lists favorites by group, and the others by namespace, each closed until you open it and showing how many of its favorites run, such as `1/3`. Click a group or namespace to open or close it; the button next to it starts or stops all of them. With more than ten, a filter above them finds one by name.

