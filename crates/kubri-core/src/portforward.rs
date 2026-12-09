//! Port-forwards from a local port to a pod, like `kubectl port-forward`.
//!
//! Each accepted connection opens its own stream to the pod, so one forward serves many
//! clients. Forwards keep running when the UI switches context, until they are stopped. A
//! forward to a Service or workload watches the target's pods and moves to the newest ready
//! one as soon as its pod goes away, starts shutting down or is no longer ready, so it
//! survives restarts and rollouts. While the target has no ready pod, the forward waits for
//! one with its local port open.
//!
//! The stream to the pod is a WebSocket in the API server's port-forward protocol: each frame
//! starts with its channel, 0 for data and 1 for errors, and the first frame on each channel
//! names the port. Kubri runs it itself instead of through kube-rs's forwarder, for two reasons
//! that ended connections early:
//!
//! - A client that stops sending (shuts down its write half) still gets the pod's answer. The
//!   protocol cannot pass that half-close on to the pod, so the stream stays open until the pod
//!   closes it, or until the pod has sent nothing for [`AFTER_CLIENT_DONE`].
//! - A ping every [`PING_EVERY`] keeps quiet connections alive through load balancers and
//!   proxies in front of the API server, which drop connections that look idle.
//!
//! A local client that leaves without sending anything, such as a check whether the port is
//! open, gives the pod its connection back after [`AFTER_SILENT_CLIENT`]. Servers like MariaDB
//! reset a connection that never signs in, and that reset is not reported as the forward's
//! error when its client is gone anyway.

use crate::Locked;
use std::collections::HashMap;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::future::BoxFuture;
use futures::{FutureExt, SinkExt, StreamExt};
use k8s_openapi::api::core::v1::{Pod, Service, ServicePort};
use k8s_openapi::apimachinery::pkg::util::intstr::IntOrString;
use kube::runtime::{WatchStreamExt, watcher};
use kube::{Api, Client, Resource};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::task::{JoinHandle, JoinSet};
use tokio_tungstenite::tungstenite::{self, Message};

/// How often a quiet stream to the pod is pinged, so nothing between drops it as idle.
pub(crate) const PING_EVERY: Duration = Duration::from_secs(20);
/// How long the stream stays open for the pod's answer once the local client stopped sending.
pub(crate) const AFTER_CLIENT_DONE: Duration = Duration::from_secs(15);
/// The same, for a client that never sent anything, such as a check whether the port is open.
/// It asked nothing, so it waits for nothing; the pod gets its connection back quickly, before
/// a server such as MariaDB gives up on it and resets it.
const AFTER_SILENT_CLIENT: Duration = Duration::from_secs(1);
/// How long a connection waits for a ready pod while its forward has none.
const WAIT_FOR_POD: Duration = Duration::from_secs(30);
/// How many favorites start at once.
const FAVORITES_AT_ONCE: usize = 6;

use crate::Kubri;
use crate::session::Session;
use crate::{Error, ObjectRef, Result};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, optional_fields = nullable)]
pub struct PortForwardRequest {
    /// A pod, a Service, or a workload whose pods should receive the traffic.
    pub target: ObjectRef,
    /// The container port, or the Service port for Services.
    pub remote_port: u16,
    /// `None` or 0 picks a free port.
    #[serde(default)]
    pub local_port: Option<u16>,
    /// Address to listen on. Defaults to `127.0.0.1`.
    #[serde(default)]
    pub address: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PortForwardInfo {
    pub id: u32,
    /// The context the forward runs in.
    pub context: String,
    pub target: ObjectRef,
    pub namespace: String,
    /// The pod that receives the traffic. While the forward waits for a pod, the one it used
    /// last, or empty when it never had one.
    pub pod: String,
    /// Whether that pod is ready and not shutting down, as far as Kubri knows.
    pub pod_ready: bool,
    /// The Service or workload has no ready pod: the local port is open, and connections wait
    /// for a pod to be ready.
    pub waiting: bool,
    /// When the forward last moved to another pod, and from which.
    pub moved: Option<PodMove>,
    pub remote_port: u16,
    /// The port on the pod, after resolving a Service's target port.
    pub pod_port: u16,
    pub address: String,
    pub local_port: u16,
    pub started: String,
    /// Connections open right now.
    pub connections: u32,
    /// Connections since the start.
    pub total_connections: u64,
    /// Bytes sent to the pod, over all connections.
    pub bytes_sent: u64,
    /// Bytes received from the pod, over all connections.
    pub bytes_received: u64,
    /// Why the last connection failed, cleared by the next successful one and when the forward
    /// picks a ready pod.
    pub error: Option<String>,
    /// How and when the last connection ended.
    pub last_end: Option<ConnectionEnd>,
}

/// A forward's move to another pod.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct PodMove {
    /// The pod it used before.
    pub from: String,
    pub at: String,
}

/// How a connection through a forward ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionEnd {
    pub at: String,
    pub by: EndedBy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum EndedBy {
    /// The pod, or the cluster on its way, closed the stream.
    Pod,
    /// The local client closed it, or stopped sending and the pod had nothing more to say.
    Client,
    /// It failed; `error` says why.
    Error,
}

/// A favorite forward, and why it could not start if it could not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FavoriteStart {
    pub favorite: crate::FavoriteForward,
    pub error: Option<String>,
}

struct Forward {
    shared: Arc<Shared>,
    task: JoinHandle<()>,
}

#[derive(Default)]
pub(crate) struct Forwards {
    next_id: u32,
    active: HashMap<u32, Forward>,
}

impl Forwards {
    pub(crate) fn list(&self) -> Vec<PortForwardInfo> {
        let mut list: Vec<_> = self.active.values().map(|f| f.shared.snapshot()).collect();
        list.sort_by_key(|f| f.id);
        list
    }

    fn shared(&self, id: u32) -> Result<Arc<Shared>> {
        self.active
            .get(&id)
            .map(|f| Arc::clone(&f.shared))
            .ok_or_else(|| Error::NotFound(format!("port-forward {id}")))
    }

    pub(crate) fn stop(&mut self, id: u32) -> Result<()> {
        let forward = self
            .active
            .remove(&id)
            .ok_or_else(|| Error::NotFound(format!("port-forward {id}")))?;
        forward.task.abort();
        Ok(())
    }

    pub(crate) fn stop_all(&mut self) {
        for (_, forward) in self.active.drain() {
            forward.task.abort();
        }
    }
}

/// Finds the pod and port to use now for a forward to a Service or workload; `None` when it
/// has no ready pod.
pub(crate) type Repick = Arc<dyn Fn() -> BoxFuture<'static, Result<Option<(String, u16)>>> + Send + Sync>;

/// Where the traffic of a forward goes.
pub(crate) struct Destination {
    pub api: Api<Pod>,
    pub namespace: String,
    /// The pod and the port on it; `None` while a Service or workload has no ready pod.
    pub pod: Option<(String, u16)>,
    /// Whether that pod is ready.
    pub ready: bool,
    /// For a Service or workload: how to find another pod.
    pub repick: Option<Repick>,
    /// Which pods to watch, so the forward moves as soon as its pod goes away.
    pub follow: Option<watcher::Config>,
}

/// Bytes through a forward, counted by its connections.
#[derive(Default)]
pub(crate) struct Traffic {
    sent: AtomicU64,
    received: AtomicU64,
}

/// What a forward's connections, its watch of pods and the list of forwards share.
struct Shared {
    info: Mutex<PortForwardInfo>,
    traffic: Traffic,
    repick: Option<Repick>,
    /// Told whenever the forward changes pods, to wake the connections waiting for one.
    changed: watch::Sender<()>,
    /// How many picks of the pod have started.
    picks: AtomicU64,
    /// Lets one pick run at a time, and holds the number of the last that worked, counted by
    /// `picks`.
    picking: tokio::sync::Mutex<u64>,
}

impl Shared {
    fn new(info: PortForwardInfo, repick: Option<Repick>) -> Self {
        Shared {
            info: Mutex::new(info),
            traffic: Traffic::default(),
            repick,
            changed: watch::Sender::new(()),
            picks: AtomicU64::new(0),
            picking: tokio::sync::Mutex::new(0),
        }
    }

    fn snapshot(&self) -> PortForwardInfo {
        let mut info = self.info.locked().clone();
        info.bytes_sent = self.traffic.sent.load(Ordering::Relaxed);
        info.bytes_received = self.traffic.received.load(Ordering::Relaxed);
        info
    }

    /// The pod and port new connections go to; `None` while the forward waits for a pod.
    fn current(&self) -> Option<(String, u16)> {
        let info = self.info.locked();
        (!info.waiting).then(|| (info.pod.clone(), info.pod_port))
    }

    /// Picks the pod to use now, and says whether there is one. Without one, a forward whose
    /// pod is `gone` waits for a pod; otherwise it stays on its pod, which is not ready.
    ///
    /// Picks run one after the other, so an older pick never overwrites a newer one. A pick
    /// asked for while another runs is left out when one that started after it was asked for
    /// worked: that one saw at least as much.
    async fn repick(&self, gone: bool) -> Result<bool> {
        let Some(repick) = &self.repick else {
            // A forward to a pod itself stays on it.
            self.info.locked().pod_ready = false;
            return Ok(false);
        };
        let asked = self.picks.load(Ordering::SeqCst);
        let mut last = self.picking.lock().await;
        if *last > asked {
            return Ok(self.settle(gone));
        }
        let number = self.picks.fetch_add(1, Ordering::SeqCst) + 1;
        let picked = repick().await?;
        *last = number;
        let found = picked.is_some();
        self.move_to(picked, gone);
        Ok(found)
    }

    /// Picks the pod again after a change to the target's pods, and says whether there is one.
    /// When that fails, the error is shown with the forward.
    async fn pick_again(&self, gone: bool) -> bool {
        self.repick(gone).await.unwrap_or_else(|err| {
            tracing::warn!(%err, "port-forward could not pick another pod");
            self.info.locked().error = Some(err.to_string());
            false
        })
    }

    /// Whether the forward has a ready pod after another pick. Without one, a forward whose pod
    /// is `gone` waits for a pod.
    fn settle(&self, gone: bool) -> bool {
        let found = {
            let info = self.info.locked();
            !info.waiting && info.pod_ready
        };
        if !found && gone {
            self.move_to(None, true);
        }
        found
    }

    fn move_to(&self, picked: Option<(String, u16)>, gone: bool) {
        {
            let mut info = self.info.locked();
            match picked {
                Some((pod, port)) => {
                    if info.pod != pod && !info.pod.is_empty() {
                        tracing::info!(id = info.id, from = %info.pod, to = %pod, "port-forward moves to another pod");
                        let from = std::mem::take(&mut info.pod);
                        info.moved = Some(PodMove { from, at: now() });
                    }
                    info.pod = pod;
                    info.pod_port = port;
                    info.pod_ready = true;
                    info.waiting = false;
                    // An error of a connection before, or of waiting for a pod, is over.
                    info.error = None;
                }
                None => {
                    info.pod_ready = false;
                    info.waiting |= gone;
                }
            }
        }
        self.changed.send_replace(());
    }

    /// Takes in a change to one of the watched pods. `Some(gone)` when the forward should pick
    /// its pod again: its own pod went away (`gone`) or is no longer usable, or it has no
    /// usable pod and this one is.
    fn seen(&self, pod: &Pod, deleted: bool) -> Option<bool> {
        let usable = !deleted && usable(pod);
        let mut info = self.info.locked();
        let ours = !info.waiting && pod.metadata.name.as_deref() == Some(info.pod.as_str());
        if !ours {
            return (usable && (info.waiting || !info.pod_ready)).then_some(false);
        }
        let was_ready = std::mem::replace(&mut info.pod_ready, usable);
        // Once its pod is not ready, a forward waits for another to be, instead of looking again
        // at every change of the pod.
        (!usable && (was_ready || deleted)).then_some(deleted)
    }

    /// Whether `pod` is the one the forward uses.
    fn uses(&self, pod: &Pod) -> bool {
        let info = self.info.locked();
        !info.waiting && pod.metadata.name.as_deref() == Some(info.pod.as_str())
    }

    /// Takes in one event of the watch of the target's pods; `Some(gone)` when the forward
    /// should pick its pod again. `listed` says whether the forward's pod was among the pods
    /// listed, while the list is read again.
    fn change(&self, event: watcher::Event<Pod>, listed: &mut bool) -> Option<bool> {
        match event {
            watcher::Event::Init => {
                *listed = false;
                None
            }
            watcher::Event::InitApply(pod) => {
                *listed |= self.uses(&pod);
                self.seen(&pod, false)
            }
            watcher::Event::Apply(pod) => self.seen(&pod, false),
            watcher::Event::Delete(pod) => self.seen(&pod, true),
            // The list no longer has the forward's pod: it went away while the watch was down.
            watcher::Event::InitDone => (!*listed && self.current().is_some()).then_some(true),
        }
    }
}

fn now() -> String {
    k8s_openapi::jiff::Timestamp::now().to_string()
}

/// Binds the local port and starts forwarding.
pub(crate) async fn start(
    forwards: &Mutex<Forwards>,
    context: String,
    request: PortForwardRequest,
    destination: Destination,
) -> Result<PortForwardInfo> {
    let address = request.address.clone().unwrap_or_else(|| "127.0.0.1".to_owned());
    let listeners = listen(&address, request.local_port.unwrap_or(0)).await?;
    let local_port = listeners[0].local_addr()?.port();

    let mut guard = forwards.locked();
    guard.next_id += 1;
    let id = guard.next_id;
    let (pod, pod_port) = destination.pod.clone().unwrap_or_default();
    let info = PortForwardInfo {
        id,
        context,
        target: request.target,
        namespace: destination.namespace.clone(),
        pod,
        pod_ready: destination.pod.is_some() && destination.ready,
        waiting: destination.pod.is_none(),
        moved: None,
        remote_port: request.remote_port,
        pod_port,
        address,
        local_port,
        started: now(),
        connections: 0,
        total_connections: 0,
        bytes_sent: 0,
        bytes_received: 0,
        error: None,
        last_end: None,
    };
    let shared = Arc::new(Shared::new(info, destination.repick));
    let client = destination.api.clone().into_client();
    let follow = destination.follow.map(|config| {
        let events = watcher(destination.api, config).default_backoff().boxed();
        follow(Arc::clone(&shared), events).boxed()
    });
    let task = tokio::spawn(serve(
        listeners,
        client,
        destination.namespace,
        Arc::clone(&shared),
        follow,
    ));
    let snapshot = shared.snapshot();
    guard.active.insert(id, Forward { shared, task });
    tracing::info!(id, pod = %snapshot.pod, port = snapshot.pod_port, local_port, waiting = snapshot.waiting, "port-forward started");
    Ok(snapshot)
}

/// Keeps a forward on a usable pod: watches the target's pods, and picks another as soon as
/// its pod goes away, starts shutting down or is no longer ready, or the first ready one
/// while it has none. For a pod itself it only keeps track of whether it is ready.
async fn follow<S>(shared: Arc<Shared>, mut events: S)
where
    S: futures::Stream<Item = watcher::Result<watcher::Event<Pod>>> + Unpin,
{
    // Whether the forward's pod was among the pods listed, while the list is read again.
    let mut listed = false;
    while let Some(event) = events.next().await {
        let event = match event {
            Ok(event) => event,
            Err(err) if ends_watching(&err) => return,
            Err(_) => continue,
        };
        let initial = matches!(event, watcher::Event::InitApply(_));
        if let Some(gone) = shared.change(event, &mut listed) {
            // The pod just picked is there, whether the pods listed so far had it or not.
            listed |= shared.pick_again(gone).await && initial;
        }
    }
}

/// Whether the watch of a forward's pods ends at `err`: when the cluster refuses it for good,
/// asking again would be refused again. A connection that cannot reach the pod still picks
/// another, and so does Reconnect.
fn ends_watching(err: &watcher::Error) -> bool {
    if refused(err) {
        tracing::warn!(%err, "port-forward cannot watch the pods of its target");
        return true;
    }
    tracing::debug!(%err, "port-forward: watching pods failed");
    false
}

/// Whether the cluster refuses to watch the pods for good, as when it is not allowed.
fn refused(err: &watcher::Error) -> bool {
    let code = match err {
        watcher::Error::InitialListFailed(kube::Error::Api(s))
        | watcher::Error::WatchStartFailed(kube::Error::Api(s))
        | watcher::Error::WatchFailed(kube::Error::Api(s)) => s.code,
        watcher::Error::WatchError(s) => s.code,
        _ => return false,
    };
    matches!(code, 403..=405)
}

/// Listens on `address`. Like kubectl, `localhost` means both loopback addresses, 127.0.0.1
/// and ::1: a client may try either, and a forward on only one of them refuses the other. ::1
/// is left out where the system has no IPv6.
async fn listen(address: &str, port: u16) -> Result<Vec<TcpListener>> {
    if address != "localhost" {
        return Ok(vec![TcpListener::bind((address, port)).await?]);
    }
    let first = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    // A free port picked for 127.0.0.1 is used for ::1 too.
    let picked = first.local_addr()?.port();
    let mut listeners = vec![first];
    match TcpListener::bind((Ipv6Addr::LOCALHOST, picked)).await {
        Ok(second) => listeners.push(second),
        // Something else listens on the port asked for: clients trying ::1 would reach it.
        Err(err) if err.kind() == std::io::ErrorKind::AddrInUse && port != 0 => return Err(err.into()),
        Err(err) => tracing::debug!(%err, "port-forward listens on 127.0.0.1 only"),
    }
    Ok(listeners)
}

/// Waits for the next connection on any of the listeners.
async fn accept(listeners: &[TcpListener]) -> std::io::Result<(TcpStream, std::net::SocketAddr)> {
    std::future::poll_fn(|cx| {
        for listener in listeners {
            if let std::task::Poll::Ready(accepted) = listener.poll_accept(cx) {
                return std::task::Poll::Ready(accepted);
            }
        }
        std::task::Poll::Pending
    })
    .await
}

async fn serve(
    listeners: Vec<TcpListener>,
    client: Client,
    namespace: String,
    shared: Arc<Shared>,
    follow: Option<BoxFuture<'static, ()>>,
) {
    // Dropping the sets when the forward is stopped closes every open connection, and ends the
    // watch of its pods.
    let mut connections = JoinSet::new();
    let mut watching = JoinSet::new();
    if let Some(follow) = follow {
        watching.spawn(follow);
    }
    loop {
        tokio::select! {
            accepted = accept(&listeners) => match accepted {
                Ok((socket, peer)) => {
                    let serving = connection(Arc::clone(&shared), client.clone(), namespace.clone(), socket, peer);
                    connections.spawn(serving);
                }
                Err(err) => {
                    tracing::warn!(%err, "port-forward accept failed");
                    shared.info.locked().error = Some(err.to_string());
                    // Out of file handles, say: wait instead of spinning while they are gone.
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
            },
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
        }
    }
}

/// Serves one local connection, and keeps count of it.
async fn connection(
    shared: Arc<Shared>,
    client: Client,
    namespace: String,
    mut socket: TcpStream,
    peer: SocketAddr,
) {
    {
        let mut info = shared.info.locked();
        info.connections += 1;
        info.total_connections += 1;
    }
    let result = to_pod(&shared, &client, &namespace, &mut socket).await;
    let mut info = shared.info.locked();
    info.connections -= 1;
    let by = match &result {
        Ok(by) => *by,
        Err(_) => EndedBy::Error,
    };
    info.last_end = Some(ConnectionEnd { at: now(), by });
    match result.map_err(Failure::message) {
        Ok(_) => info.error = None,
        Err(err) => {
            tracing::warn!(%peer, pod = %info.pod, port = info.pod_port, %err, "port-forward connection failed");
            info.error = Some(err);
        }
    }
}

/// Copies a local connection to and from the forward's pod. It waits for a pod while there is
/// none, and when the stream to the pod does not open, as when the pod is gone after a restart
/// or rollout, it tries the pod picked now.
async fn to_pod(
    shared: &Shared,
    client: &Client,
    namespace: &str,
    socket: &mut TcpStream,
) -> Result<EndedBy, Failure> {
    let found = match shared.current() {
        Some(found) => Some(found),
        // A client that leaves while the forward waits for a pod ends its connection.
        None => tokio::select! {
            found = destination(shared) => found,
            () = left(socket) => return Ok(EndedBy::Client),
        },
    };
    let Some((pod, port)) = found else {
        return Err(Failure::Open(format!(
            "no pod was ready within {} seconds",
            WAIT_FOR_POD.as_secs()
        )));
    };
    let result = connect(client, namespace, &pod, port, socket, &shared.traffic).await;
    let Err(Failure::Open(err)) = &result else {
        return result;
    };
    if shared.repick.is_none() {
        return result;
    }
    match shared.repick(false).await {
        Ok(true) => match shared.current() {
            Some((pod, port)) => connect(client, namespace, &pod, port, socket, &shared.traffic).await,
            None => result,
        },
        Ok(false) => Err(Failure::Open(format!("{err}; no other pod is ready"))),
        Err(again) => Err(Failure::Open(format!("{err}; no other pod: {again}"))),
    }
}

/// The pod and port for a new connection. While the forward has none, it looks once, then
/// waits up to [`WAIT_FOR_POD`] for a pod to be ready.
async fn destination(shared: &Shared) -> Option<(String, u16)> {
    let mut changed = shared.changed.subscribe();
    if let Some(found) = shared.current() {
        return Some(found);
    }
    if let Err(err) = shared.repick(false).await {
        tracing::debug!(%err, "port-forward: looking for a ready pod failed");
    }
    let wait = async {
        loop {
            if let Some(found) = shared.current() {
                return Some(found);
            }
            if changed.changed().await.is_err() {
                return None;
            }
        }
    };
    tokio::time::timeout(WAIT_FOR_POD, wait).await.ok().flatten()
}

/// Ends when the local client closes its connection without having sent anything. Nothing is
/// read: what a client sent stays for the pod, and once it sent something this never ends.
async fn left(socket: &TcpStream) {
    let mut first = [0u8; 1];
    if matches!(socket.peek(&mut first).await, Ok(0) | Err(_)) {
        return;
    }
    std::future::pending().await
}

enum Failure {
    /// The stream to the pod did not open, as when the pod is gone.
    Open(String),
    /// The connection broke while copying.
    Copy(String),
}

impl Failure {
    fn message(self) -> String {
        match self {
            Failure::Open(m) | Failure::Copy(m) => m,
        }
    }
}

/// Copies one local connection to and from the pod.
async fn connect(
    client: &Client,
    namespace: &str,
    pod: &str,
    port: u16,
    socket: &mut TcpStream,
    traffic: &Traffic,
) -> Result<EndedBy, Failure> {
    let open = |e: kube::Error| Failure::Open(Error::from(e).to_string());
    let request = kube::core::Request::new(Pod::url_path(&(), Some(namespace)))
        .portforward(pod, &[port])
        .map_err(|e| open(kube::Error::BuildRequest(e)))?;
    let stream = client.connect(request).await.map_err(open)?.into_stream();
    relay(stream, socket, traffic, PING_EVERY, AFTER_CLIENT_DONE).await
}

/// Relays bytes between a local connection and the port-forward stream of one port, until
/// the pod closes it, the local client goes away, or the cluster reports an error.
async fn relay<W, L>(
    ws: W,
    local: L,
    traffic: &Traffic,
    ping_every: Duration,
    after_done: Duration,
) -> Result<EndedBy, Failure>
where
    W: futures::Stream<Item = Result<Message, tungstenite::Error>>
        + futures::Sink<Message, Error = tungstenite::Error>
        + Unpin,
    L: AsyncRead + AsyncWrite + Unpin,
{
    let (mut to_pod, mut from_pod) = ws.split();
    let (mut reader, mut writer) = tokio::io::split(local);
    let mut buffer = vec![0u8; 32 * 1024];
    // The first frame on each channel only names the port.
    let mut named = [false, false];
    let mut client_sent = false;
    let mut client_done = false;
    // Once the client stopped sending: how long the pod may stay quiet before the end.
    let mut wait = after_done;
    let mut ping = tokio::time::interval_at(tokio::time::Instant::now() + ping_every, ping_every);
    // Once the client stopped sending: when the pod last sent something.
    let quiet = tokio::time::sleep(after_done);
    tokio::pin!(quiet);
    let result = loop {
        tokio::select! {
            read = reader.read(&mut buffer), if !client_done => match read {
                Ok(0) => {
                    // A half-close, or the client went away: wait for what the pod still sends.
                    client_done = true;
                    if !client_sent {
                        wait = after_done.min(AFTER_SILENT_CLIENT);
                    }
                    quiet.as_mut().reset(tokio::time::Instant::now() + wait);
                }
                Ok(n) => {
                    client_sent = true;
                    let mut frame = Vec::with_capacity(n + 1);
                    frame.push(0);
                    frame.extend_from_slice(&buffer[..n]);
                    if let Err(e) = to_pod.send(Message::binary(frame)).await {
                        break Err(Failure::Copy(e.to_string()));
                    }
                    traffic.sent.fetch_add(n as u64, Ordering::Relaxed);
                }
                Err(e) => break Err(Failure::Copy(e.to_string())),
            },
            message = from_pod.next() => match message {
                None | Some(Ok(Message::Close(_))) => break Ok(EndedBy::Pod),
                Some(Err(e)) => {
                    let done = client_done || closed(&mut reader, &mut buffer);
                    break failed(e.to_string(), done, &mut writer);
                }
                Some(Ok(Message::Binary(frame))) => {
                    let Some((&channel, mut data)) = frame.split_first() else { continue };
                    let channel = usize::from(channel);
                    if channel > 1 {
                        continue;
                    }
                    if !named[channel] {
                        named[channel] = true;
                        data = data.get(2..).unwrap_or_default();
                    }
                    if data.is_empty() {
                        continue;
                    }
                    if channel == 1 {
                        let message = String::from_utf8_lossy(data).trim().to_owned();
                        let done = client_done || closed(&mut reader, &mut buffer);
                        break failed(message, done, &mut writer);
                    }
                    if writer.write_all(data).await.is_err() {
                        // The client is gone for good.
                        break Ok(EndedBy::Client);
                    }
                    traffic.received.fetch_add(data.len() as u64, Ordering::Relaxed);
                    if client_done {
                        quiet.as_mut().reset(tokio::time::Instant::now() + wait);
                    }
                }
                Some(Ok(_)) => {}
            },
            _ = ping.tick() => {
                if let Err(e) = to_pod.send(Message::Ping(Vec::new().into())).await {
                    break Err(Failure::Copy(e.to_string()));
                }
            }
            () = &mut quiet, if client_done => break Ok(EndedBy::Client),
        }
    };
    // The client sees the end of the pod's answer; the pod's side is closed with the stream.
    let _ = writer.shutdown().await;
    let _ = to_pod.close().await;
    result
}

/// Whether the client has closed its side already, as far as can be told without waiting. The
/// pod's error can come in before the end of the client's stream was read, when both arrive at
/// once.
fn closed<R: AsyncRead + Unpin>(reader: &mut R, buffer: &mut [u8]) -> bool {
    matches!(reader.read(buffer).now_or_never(), Some(Ok(0)))
}

/// How a connection ends on an error from the pod's side. Once the local client has stopped
/// sending, it may be gone for good, and a server then often resets the connection nobody
/// answers on: MariaDB does when a client leaves before it signed in. That is no failure of the
/// forward. The client counts as gone when writing nothing to it fails, as it does once its
/// socket was reset because Kubri passed something on after it closed. A client that only
/// stopped sending still waits for the answer, and the error is its connection's.
fn failed<W: AsyncWrite + Unpin>(
    message: String,
    client_done: bool,
    writer: &mut W,
) -> Result<EndedBy, Failure> {
    if client_done && matches!(writer.write(&[]).now_or_never(), Some(Err(_))) {
        tracing::debug!(%message, "port-forward: the pod ended a connection whose client is gone");
        return Ok(EndedBy::Client);
    }
    Err(Failure::Copy(message))
}

/// The port of a Service with the number `port`.
pub(crate) fn service_port(service: &Service, port: u16) -> Result<&ServicePort> {
    let ports = service.spec.as_ref().and_then(|s| s.ports.as_ref());
    ports
        .into_iter()
        .flatten()
        .find(|p| p.port == i32::from(port))
        .ok_or_else(|| Error::Unsupported(format!("the service has no port {port}")))
}

/// Maps a Service port to the port its pods listen on. Named target ports are looked up
/// in the pod's container ports.
pub(crate) fn service_target_port(service: &Service, port: u16, pod: &Pod) -> Result<u16> {
    match &service_port(service, port)?.target_port {
        None => Ok(port),
        Some(IntOrString::Int(target)) => {
            u16::try_from(*target).map_err(|_| Error::Unsupported(format!("invalid target port {target}")))
        }
        Some(IntOrString::String(name)) => container_port(pod, name)
            .ok_or_else(|| Error::Unsupported(format!("no container in the pod has a port named {name}"))),
    }
}

fn container_port(pod: &Pod, name: &str) -> Option<u16> {
    let containers = &pod.spec.as_ref()?.containers;
    let port = containers
        .iter()
        .flat_map(|c| c.ports.iter().flatten())
        .find(|p| p.name.as_deref() == Some(name))?;
    u16::try_from(port.container_port).ok()
}

/// The pod that should receive the traffic: the newest that runs, is ready and is not
/// shutting down. In a rollout that is a pod of the new version, which stays; repeated
/// forwards land on the same pod, the name deciding between pods of the same age.
pub(crate) fn pick_pod(pods: Vec<Pod>) -> Option<Pod> {
    pods.into_iter().filter(usable).max_by(|a, b| {
        let key = |p: &Pod| (p.metadata.creation_timestamp.clone(), p.metadata.name.clone());
        key(a).cmp(&key(b))
    })
}

/// Whether a pod can take a forward's traffic: it is ready and not shutting down. A pod that
/// was told to stop stays ready until its containers end, but is about to go.
pub(crate) fn usable(pod: &Pod) -> bool {
    pod.metadata.deletion_timestamp.is_none() && is_ready(pod)
}

fn is_ready(pod: &Pod) -> bool {
    let Some(status) = &pod.status else {
        return false;
    };
    status.phase.as_deref() == Some("Running")
        && status
            .conditions
            .iter()
            .flatten()
            .any(|c| c.type_ == "Ready" && c.status == "True")
}

/// Why a member of a team cannot listen on another address than the server's own.
pub(crate) const TEAM_LOOPBACK: &str = "On a Kubri shared by a team, port-forwards listen only on the server's own address, 127.0.0.1 or localhost.";

/// Whether a listening address is reachable only from the computer itself.
fn loopback(address: Option<&str>) -> bool {
    match address {
        None | Some("localhost") => true,
        Some(address) => address
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback()),
    }
}

/// Rejects listening addresses that are not IPs or `localhost`, before anything is bound.
pub(crate) fn validate_address(address: Option<&str>) -> Result<()> {
    match address {
        None | Some("localhost") => Ok(()),
        Some(address) => address
            .parse::<std::net::IpAddr>()
            .map(|_| ())
            .map_err(|_| Error::Unsupported(format!("invalid listen address {address}"))),
    }
}

/// How a forward to a Service or workload finds the pod to use now.
fn repicker(session: &Arc<Session>, target: &ObjectRef, remote_port: u16) -> Repick {
    let session = Arc::clone(session);
    let target = target.clone();
    Arc::new(move || {
        let session = Arc::clone(&session);
        let target = target.clone();
        Box::pin(async move {
            let picked = session.forward_destination(&target, remote_port).await?.pod;
            Ok(picked.map(|(pod, port)| (pod.metadata.name.unwrap_or_default(), port)))
        })
    })
}

impl Kubri {
    /// Running port-forwards, of every context.
    pub fn port_forwards(&self) -> Vec<PortForwardInfo> {
        self.forwards.locked().list()
    }

    /// Forwards a local port to a pod. For a Service or workload the newest ready pod is
    /// picked, and a Service port is mapped to the pod port it targets; when that pod goes
    /// away, the forward picks another. Without a ready pod, the forward starts and waits for
    /// one.
    pub async fn start_port_forward(&self, request: PortForwardRequest) -> Result<PortForwardInfo> {
        validate_address(request.address.as_deref())?;
        // On a Kubri shared by a team the port opens on the server, and anyone who reaches its
        // network could use it, with the person's permissions.
        if self.person().is_some() && !loopback(request.address.as_deref()) {
            return Err(Error::Unsupported(TEAM_LOOPBACK.into()));
        }
        let target = &request.target;
        let session = self.object_session(target).await?;
        let api = session.pod_api(target.namespace.as_deref())?;
        let found = session.forward_destination(target, request.remote_port).await?;
        let picked = found.pod;
        let (repick, follow) = match &found.selector {
            None => {
                let config = watcher::Config::default().fields(&format!("metadata.name={}", target.name));
                (None, config)
            }
            Some(selector) => {
                let repick = repicker(&session, target, request.remote_port);
                (Some(repick), watcher::Config::default().labels(selector))
            }
        };
        let destination = Destination {
            namespace: api.namespace().unwrap_or_default().to_owned(),
            ready: picked.as_ref().is_some_and(|(pod, _)| usable(pod)),
            pod: picked.map(|(pod, port)| (pod.metadata.name.unwrap_or_default(), port)),
            api,
            repick,
            follow: Some(follow),
        };
        start(&self.forwards, session.info.context.clone(), request, destination).await
    }

    /// Picks the pod of a forward to a Service or workload again now: the newest ready one.
    /// Connections that are open stay where they are.
    pub async fn reconnect_port_forward(&self, id: u32) -> Result<PortForwardInfo> {
        let shared = self.forwards.locked().shared(id)?;
        if shared.repick.is_none() {
            return Err(Error::Unsupported(
                "a port-forward to a pod cannot move to another pod".into(),
            ));
        }
        shared.repick(false).await?;
        Ok(shared.snapshot())
    }

    /// Starts the connected context's favorite port-forwards that start on connect and are not
    /// running yet, a few at a time, and says which could not start, in the favorites' order.
    pub async fn start_favorite_forwards(&self) -> Result<Vec<FavoriteStart>> {
        let context = self.session().await?.info.context.clone();
        let running = self.port_forwards();
        let favorites = self.settings().context(&context).forwards;
        let todo = favorites.into_iter().filter(|favorite| {
            favorite.start_on_connect
                && !running
                    .iter()
                    .any(|f| f.context == context && favorite.matches(f))
        });
        let starts = todo.map(|favorite| {
            let request = PortForwardRequest {
                target: ObjectRef {
                    context: Some(context.clone()),
                    ..favorite.target.clone()
                },
                remote_port: favorite.remote_port,
                local_port: Some(favorite.local_port),
                address: Some(favorite.address.clone()).filter(|a| !a.is_empty()),
            };
            async move {
                let error = self
                    .start_port_forward(request)
                    .await
                    .err()
                    .map(|e| e.to_string());
                FavoriteStart { favorite, error }
            }
        });
        Ok(futures::stream::iter(starts)
            .buffered(FAVORITES_AT_ONCE)
            .collect()
            .await)
    }

    pub fn stop_port_forward(&self, id: u32) -> Result<()> {
        self.forwards.locked().stop(id)
    }

    /// Which of `ports` something already listens on at `address` (127.0.0.1 when left out),
    /// so favorites can be given free local ports. Ports of Kubri's own forwards count as taken.
    pub async fn ports_in_use(&self, address: Option<String>, ports: Vec<u16>) -> Result<Vec<u16>> {
        ports_in_use(address, ports).await
    }
}

/// The most ports one [`Kubri::ports_in_use`] call tries.
const MOST_PORTS_TRIED: usize = 2000;

async fn ports_in_use(address: Option<String>, mut ports: Vec<u16>) -> Result<Vec<u16>> {
    validate_address(address.as_deref())?;
    let address = address
        .filter(|a| !a.is_empty())
        .unwrap_or_else(|| "127.0.0.1".to_owned());
    ports.sort_unstable();
    ports.dedup();
    let mut taken = Vec::new();
    for port in ports.into_iter().filter(|p| *p != 0).take(MOST_PORTS_TRIED) {
        // Bound and closed again at once; only a port that cannot be bound is taken.
        if listen(&address, port).await.is_err() {
            taken.push(port);
        }
    }
    Ok(taken)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio_tungstenite::WebSocketStream;
    use tokio_tungstenite::tungstenite::protocol::Role;

    type PodSide = WebSocketStream<tokio::io::DuplexStream>;

    /// A relay between a local connection and a fake API server, both returned.
    async fn relaying(
        ping: Duration,
        after: Duration,
    ) -> (
        tokio::io::DuplexStream,
        PodSide,
        JoinHandle<Result<EndedBy, Failure>>,
    ) {
        let (local, client) = tokio::io::duplex(1 << 20);
        let (ours, theirs) = tokio::io::duplex(1 << 20);
        let ws = WebSocketStream::from_raw_socket(ours, Role::Client, None).await;
        let pod = WebSocketStream::from_raw_socket(theirs, Role::Server, None).await;
        let task = tokio::spawn(async move { relay(ws, local, &Traffic::default(), ping, after).await });
        (client, pod, task)
    }

    /// What the API server sends first: the port, on the data and the error channel.
    async fn name_port(pod: &mut PodSide) {
        pod.send(Message::binary(vec![0, 0x50, 0])).await.unwrap();
        pod.send(Message::binary(vec![1, 0x50, 0])).await.unwrap();
    }

    async fn next_data(pod: &mut PodSide) -> Vec<u8> {
        loop {
            match pod.next().await.unwrap().unwrap() {
                Message::Binary(b) => return b.to_vec(),
                _ => continue,
            }
        }
    }

    #[tokio::test]
    async fn relays_both_ways() {
        let (mut client, mut pod, task) = relaying(PING_EVERY, AFTER_CLIENT_DONE).await;
        name_port(&mut pod).await;
        client.write_all(b"ping").await.unwrap();
        assert_eq!(next_data(&mut pod).await, b"\0ping");
        pod.send(Message::binary(b"\0pong".to_vec())).await.unwrap();
        let mut answer = [0u8; 4];
        client.read_exact(&mut answer).await.unwrap();
        assert_eq!(&answer, b"pong");
        pod.close(None).await.unwrap();
        assert!(matches!(task.await.unwrap(), Ok(EndedBy::Pod)));
        // The client sees the end.
        assert_eq!(client.read(&mut answer).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn a_client_that_stops_sending_still_gets_the_answer() {
        let (mut client, mut pod, task) = relaying(PING_EVERY, AFTER_CLIENT_DONE).await;
        name_port(&mut pod).await;
        client.write_all(b"GET / HTTP/1.0\r\n\r\n").await.unwrap();
        client.shutdown().await.unwrap();
        assert_eq!(next_data(&mut pod).await, b"\0GET / HTTP/1.0\r\n\r\n");
        let body = vec![7u8; 300_000];
        for chunk in body.chunks(10_000) {
            let mut frame = vec![0];
            frame.extend_from_slice(chunk);
            pod.send(Message::binary(frame)).await.unwrap();
        }
        pod.close(None).await.unwrap();
        let mut got = Vec::new();
        client.read_to_end(&mut got).await.unwrap();
        assert_eq!(got, body);
        assert!(matches!(task.await.unwrap(), Ok(EndedBy::Pod)));
    }

    #[tokio::test(start_paused = true)]
    async fn ends_when_the_pod_stays_quiet_after_the_client_is_done() {
        let (mut client, mut pod, task) = relaying(Duration::from_secs(3600), Duration::from_secs(30)).await;
        name_port(&mut pod).await;
        client.shutdown().await.unwrap();
        let pod_side = tokio::spawn(async move { while pod.next().await.is_some() {} });
        assert!(matches!(task.await.unwrap(), Ok(EndedBy::Client)));
        let mut rest = Vec::new();
        client.read_to_end(&mut rest).await.unwrap();
        assert!(rest.is_empty());
        pod_side.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn pings_a_quiet_stream() {
        let (_client, mut pod, task) = relaying(Duration::from_secs(20), AFTER_CLIENT_DONE).await;
        name_port(&mut pod).await;
        let first = pod.next().await.unwrap().unwrap();
        assert!(matches!(first, Message::Ping(_)), "unexpected {first:?}");
        task.abort();
    }

    #[tokio::test]
    async fn reports_the_clusters_error() {
        let (_client, mut pod, task) = relaying(PING_EVERY, AFTER_CLIENT_DONE).await;
        name_port(&mut pod).await;
        let mut frame = vec![1];
        frame.extend_from_slice(b"connection refused");
        pod.send(Message::binary(frame)).await.unwrap();
        match task.await.unwrap() {
            Err(Failure::Copy(message)) => assert_eq!(message, "connection refused"),
            _ => panic!("expected the error"),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_client_that_sent_nothing_does_not_hold_the_pod() {
        // A check whether the port is open: connect, then close.
        let (mut client, mut pod, task) = relaying(Duration::from_secs(3600), Duration::from_secs(30)).await;
        name_port(&mut pod).await;
        client.shutdown().await.unwrap();
        let started = tokio::time::Instant::now();
        let pod_side = tokio::spawn(async move { while pod.next().await.is_some() {} });
        assert!(matches!(task.await.unwrap(), Ok(EndedBy::Client)));
        assert!(started.elapsed() <= AFTER_SILENT_CLIENT);
        pod_side.await.unwrap();
    }

    #[tokio::test]
    async fn the_pod_resetting_a_connection_whose_client_is_gone_is_no_failure() {
        let (mut client, mut pod, task) = relaying(PING_EVERY, AFTER_CLIENT_DONE).await;
        name_port(&mut pod).await;
        client.write_all(b"hello").await.unwrap();
        assert_eq!(next_data(&mut pod).await, b"\0hello");
        drop(client);
        let mut frame = vec![1];
        frame.extend_from_slice(b"read: connection reset by peer");
        pod.send(Message::binary(frame)).await.unwrap();
        assert!(matches!(task.await.unwrap(), Ok(EndedBy::Client)));
    }

    #[tokio::test]
    async fn a_client_waiting_for_the_answer_sees_the_error() {
        let (mut client, mut pod, task) = relaying(PING_EVERY, AFTER_CLIENT_DONE).await;
        name_port(&mut pod).await;
        client.write_all(b"hello").await.unwrap();
        client.shutdown().await.unwrap();
        assert_eq!(next_data(&mut pod).await, b"\0hello");
        let mut frame = vec![1];
        frame.extend_from_slice(b"read: connection reset by peer");
        pod.send(Message::binary(frame)).await.unwrap();
        match task.await.unwrap() {
            Err(Failure::Copy(message)) => assert_eq!(message, "read: connection reset by peer"),
            _ => panic!("expected the error"),
        }
    }

    #[tokio::test]
    async fn localhost_listens_on_both_loopback_addresses() {
        let listeners = listen("localhost", 0).await.unwrap();
        let port = listeners[0].local_addr().unwrap().port();
        assert_eq!(listeners[0].local_addr().unwrap().ip(), Ipv4Addr::LOCALHOST);
        let ipv6 = std::net::TcpListener::bind((Ipv6Addr::LOCALHOST, 0)).is_ok();
        assert_eq!(listeners.len(), if ipv6 { 2 } else { 1 });
        for listener in &listeners {
            assert_eq!(listener.local_addr().unwrap().port(), port);
        }
        // Both addresses reach the forward.
        let accepting = tokio::spawn(async move {
            for _ in 0..listeners.len() {
                accept(&listeners).await.unwrap();
            }
        });
        TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.unwrap();
        if ipv6 {
            TcpStream::connect((Ipv6Addr::LOCALHOST, port)).await.unwrap();
        }
        accepting.await.unwrap();
    }

    #[tokio::test]
    async fn localhost_refuses_a_port_in_use() {
        let taken = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = taken.local_addr().unwrap().port();
        assert!(listen("localhost", port).await.is_err());
        assert!(listen("127.0.0.1", port).await.is_err());
    }

    #[tokio::test]
    async fn finds_ports_in_use() {
        let taken = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = taken.local_addr().unwrap().port();
        let free = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let free_port = free.local_addr().unwrap().port();
        drop(free);
        let found = ports_in_use(None, vec![free_port, port, port, 0]).await.unwrap();
        assert_eq!(found, vec![port]);
        assert!(ports_in_use(Some("nowhere".into()), vec![port]).await.is_err());
    }

    fn pod(name: &str, created: &str, ready: bool) -> Pod {
        serde_json::from_value(json!({
            "metadata": { "name": name, "creationTimestamp": created },
            "spec": { "containers": [{ "name": "app", "ports": [{ "name": "http", "containerPort": 8080 }] }] },
            "status": {
                "phase": "Running",
                "conditions": [{ "type": "Ready", "status": if ready { "True" } else { "False" } }]
            }
        }))
        .unwrap()
    }

    fn service() -> Service {
        serde_json::from_value(json!({ "spec": { "ports": [
            { "name": "web", "port": 80, "targetPort": "http" },
            { "name": "admin", "port": 9000, "targetPort": 9001 },
            { "name": "same", "port": 7000 }
        ] } }))
        .unwrap()
    }

    #[test]
    fn resolves_service_target_ports() {
        let pod = pod("web-1", "2026-10-27T10:00:00Z", true);
        assert_eq!(service_target_port(&service(), 80, &pod).unwrap(), 8080);
        assert_eq!(service_target_port(&service(), 9000, &pod).unwrap(), 9001);
        assert_eq!(service_target_port(&service(), 7000, &pod).unwrap(), 7000);
        assert!(service_target_port(&service(), 1234, &pod).is_err());
    }

    fn terminating(mut pod: Pod) -> Pod {
        pod.metadata.deletion_timestamp = serde_json::from_value(json!("2026-10-27T13:00:00Z")).unwrap();
        pod
    }

    #[test]
    fn picks_the_newest_ready_pod() {
        let pods = vec![
            pod("old", "2026-10-27T10:00:00Z", true),
            pod("broken", "2026-10-27T13:00:00Z", false),
            pod("new", "2026-10-27T12:00:00Z", true),
        ];
        assert_eq!(pick_pod(pods).unwrap().metadata.name.as_deref(), Some("new"));
        assert!(pick_pod(vec![pod("broken", "2026-10-27T09:00:00Z", false)]).is_none());
        // Pods of the same age: always the same one, in whatever order they are listed.
        let twins = vec![
            pod("b", "2026-10-27T10:00:00Z", true),
            pod("a", "2026-10-27T10:00:00Z", true),
        ];
        let reversed = twins.iter().rev().cloned().collect();
        assert_eq!(
            pick_pod(twins).unwrap().metadata.name,
            pick_pod(reversed).unwrap().metadata.name
        );
    }

    #[test]
    fn skips_pods_that_shut_down() {
        // In a rollout, the old pod is told to stop and stays ready for a while.
        let going = terminating(pod("going", "2026-10-27T12:00:00Z", true));
        assert!(is_ready(&going) && !usable(&going));
        let pods = vec![going.clone(), pod("staying", "2026-10-27T10:00:00Z", true)];
        assert_eq!(pick_pod(pods).unwrap().metadata.name.as_deref(), Some("staying"));
        assert!(pick_pod(vec![going]).is_none());
    }

    #[tokio::test]
    async fn counts_the_bytes_both_ways() {
        let (local, mut client) = tokio::io::duplex(1 << 16);
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let ws = WebSocketStream::from_raw_socket(ours, Role::Client, None).await;
        let mut pod = WebSocketStream::from_raw_socket(theirs, Role::Server, None).await;
        let traffic = Arc::new(Traffic::default());
        let counted = Arc::clone(&traffic);
        let task =
            tokio::spawn(async move { relay(ws, local, &counted, PING_EVERY, AFTER_CLIENT_DONE).await });
        name_port(&mut pod).await;
        client.write_all(b"hello").await.unwrap();
        assert_eq!(next_data(&mut pod).await, b"\0hello");
        pod.send(Message::binary(b"\0answer".to_vec())).await.unwrap();
        let mut answer = [0u8; 6];
        client.read_exact(&mut answer).await.unwrap();
        pod.close(None).await.unwrap();
        task.await.unwrap().ok().unwrap();
        assert_eq!(traffic.sent.load(Ordering::Relaxed), 5);
        // The port named first is not the pod's data.
        assert_eq!(traffic.received.load(Ordering::Relaxed), 6);
    }

    fn shared(pod: &str, repick: Option<Repick>) -> Shared {
        let info = PortForwardInfo {
            id: 1,
            context: "kind".into(),
            target: serde_json::from_value(json!({
                "resource": { "group": "apps", "version": "v1", "plural": "deployments" },
                "namespace": "shop", "name": "web"
            }))
            .unwrap(),
            namespace: "shop".into(),
            pod: pod.into(),
            pod_ready: !pod.is_empty(),
            waiting: pod.is_empty(),
            moved: None,
            remote_port: 80,
            pod_port: 8080,
            address: "127.0.0.1".into(),
            local_port: 1,
            started: String::new(),
            connections: 0,
            total_connections: 0,
            bytes_sent: 0,
            bytes_received: 0,
            error: None,
            last_end: None,
        };
        Shared::new(info, repick)
    }

    #[test]
    fn looks_for_another_pod_when_its_own_is_no_longer_usable() {
        let forward = shared("web-1", None);
        let other = pod("web-2", "2026-10-27T12:00:00Z", true);
        // Another pod changing does not matter while its own is fine.
        assert_eq!(forward.seen(&other, false), None);
        assert_eq!(
            forward.seen(&pod("web-1", "2026-10-27T10:00:00Z", true), false),
            None
        );
        // Its own pod shuts down: look for another.
        let going = terminating(pod("web-1", "2026-10-27T10:00:00Z", true));
        assert_eq!(forward.seen(&going, false), Some(false));
        assert!(!forward.info.locked().pod_ready);
        // Not again at every change of it, but when another pod is ready, or it is gone.
        assert_eq!(forward.seen(&going, false), None);
        assert_eq!(forward.seen(&other, false), Some(false));
        assert_eq!(forward.seen(&going, true), Some(true));
    }

    #[test]
    fn records_a_move_to_another_pod() {
        let forward = shared("web-1", None);
        forward.info.locked().error = Some("no pod was ready within 30 seconds".into());
        forward.move_to(Some(("web-2".into(), 8080)), false);
        let info = forward.snapshot();
        assert_eq!(info.pod, "web-2");
        assert_eq!(info.moved.unwrap().from, "web-1");
        // The error from before it had a ready pod is over.
        assert_eq!(info.error, None);
        // Gone with no other pod: it waits, and remembers the pod it had.
        forward.move_to(None, true);
        let info = forward.snapshot();
        assert!(info.waiting && !info.pod_ready);
        assert_eq!(info.pod, "web-2");
        assert_eq!(forward.current(), None);
        // A pod that is only not ready keeps the forward.
        let forward = shared("web-1", None);
        forward.move_to(None, false);
        assert_eq!(forward.current(), Some(("web-1".into(), 8080)));
    }

    /// A way to pick pods that answers with `answers` in turn, the last one again and again,
    /// each after its delay, and counts how often it picked.
    fn picker(answers: Vec<(Duration, Option<&'static str>)>) -> (Repick, Arc<AtomicU64>) {
        let calls = Arc::new(AtomicU64::new(0));
        let counted = Arc::clone(&calls);
        let repick: Repick = Arc::new(move || {
            let n = usize::try_from(counted.fetch_add(1, Ordering::SeqCst)).unwrap();
            let (delay, pod) = answers[n.min(answers.len() - 1)];
            Box::pin(async move {
                tokio::time::sleep(delay).await;
                Ok(pod.map(|p| (p.to_owned(), 8080)))
            })
        });
        (repick, calls)
    }

    #[tokio::test(start_paused = true)]
    async fn an_older_pick_does_not_overwrite_a_newer_one() {
        // The first pick is slow and finds no ready pod; the one asked for while it runs finds one.
        let (repick, calls) = picker(vec![
            (Duration::from_secs(5), None),
            (Duration::ZERO, Some("web-2")),
        ]);
        let forward = Arc::new(shared("web-1", Some(repick)));
        let first = tokio::spawn({
            let forward = Arc::clone(&forward);
            async move { forward.repick(false).await.unwrap() }
        });
        tokio::task::yield_now().await;
        assert!(forward.repick(true).await.unwrap());
        assert!(!first.await.unwrap());
        let info = forward.snapshot();
        assert_eq!(info.pod, "web-2");
        assert!(info.pod_ready && !info.waiting);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn picks_asked_for_at_once_are_done_once_or_twice() {
        let (repick, calls) = picker(vec![(Duration::from_secs(1), Some("web-2"))]);
        let forward = Arc::new(shared("", Some(repick)));
        let picks: Vec<_> = (0..5)
            .map(|_| {
                let forward = Arc::clone(&forward);
                tokio::spawn(async move { forward.repick(false).await.unwrap() })
            })
            .collect();
        for pick in picks {
            assert!(pick.await.unwrap());
        }
        assert!(calls.load(Ordering::SeqCst) <= 2, "{calls:?}");
        assert_eq!(forward.current(), Some(("web-2".into(), 8080)));
    }

    #[tokio::test]
    async fn a_pod_picked_while_the_pods_are_listed_again_counts_as_listed() {
        // The forward waits; the list read again has a ready pod, which it moves to at once.
        let (repick, calls) = picker(vec![(Duration::ZERO, Some("web-2"))]);
        let forward = Arc::new(shared("", Some(repick)));
        let events = futures::stream::iter(vec![
            Ok(watcher::Event::Init),
            Ok(watcher::Event::InitApply(pod(
                "web-2",
                "2026-10-27T12:00:00Z",
                true,
            ))),
            Ok(watcher::Event::InitDone),
        ]);
        follow(Arc::clone(&forward), events).await;
        assert_eq!(forward.current(), Some(("web-2".into(), 8080)));
        // Not picked again at the end of the list, as if the pod were gone.
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    fn api_error(code: u16) -> watcher::Error {
        let status = serde_json::from_value(json!({
            "status": "Failure", "message": "no", "reason": "", "code": code
        }))
        .unwrap();
        watcher::Error::WatchStartFailed(kube::Error::Api(Box::new(status)))
    }

    #[tokio::test(start_paused = true)]
    async fn stops_watching_pods_when_the_cluster_does_not_allow_it() {
        assert!(refused(&api_error(403)) && refused(&api_error(405)));
        assert!(!refused(&api_error(500)) && !refused(&watcher::Error::NoResourceVersion));
        let watching = |code| {
            let events = futures::stream::iter(vec![Err(api_error(code))]).chain(futures::stream::pending());
            tokio::time::timeout(
                Duration::from_secs(60),
                follow(Arc::new(shared("web-1", None)), events),
            )
        };
        assert!(watching(403).await.is_ok(), "it stops when refused");
        assert!(watching(500).await.is_err(), "it goes on after other errors");
    }

    #[test]
    fn validates_listen_addresses() {
        assert!(validate_address(None).is_ok());
        assert!(validate_address(Some("0.0.0.0")).is_ok());
        assert!(validate_address(Some("::1")).is_ok());
        assert!(validate_address(Some("localhost")).is_ok());
        assert!(validate_address(Some("evil.example.com")).is_err());
    }

    #[tokio::test]
    async fn team_members_forward_only_on_the_servers_own_address() {
        assert!(loopback(None) && loopback(Some("localhost")) && loopback(Some("127.0.0.1")));
        assert!(loopback(Some("::1")));
        assert!(!loopback(Some("0.0.0.0")) && !loopback(Some("10.0.0.5")) && !loopback(Some("::")));
        let member =
            Kubri::from_kubeconfig(Default::default()).for_person(crate::ActAs::Impersonate(crate::Person {
                name: "alice".into(),
                groups: vec![],
            }));
        let request: PortForwardRequest = serde_json::from_value(json!({
            "target": { "resource": { "group": "", "version": "v1", "plural": "pods" }, "namespace": "shop", "name": "web-1" },
            "remotePort": 8080,
            "address": "0.0.0.0"
        }))
        .unwrap();
        let err = member.start_port_forward(request).await.unwrap_err().to_string();
        assert!(err.contains("shared by a team"), "{err}");
    }

    #[test]
    fn request_defaults_to_a_free_local_port() {
        let request: PortForwardRequest = serde_json::from_value(json!({
            "target": { "resource": { "group": "", "version": "v1", "plural": "pods" }, "namespace": "shop", "name": "web-1" },
            "remotePort": 8080
        }))
        .unwrap();
        assert_eq!(request.local_port, None);
        assert_eq!(request.address, None);
    }

    #[tokio::test]
    async fn forwards_can_be_listed_and_stopped() {
        let (client, _) = crate::testing::client(|_| (400, crate::testing::status(400, "no upgrade")));
        let forwards = Mutex::new(Forwards::default());
        let request: PortForwardRequest = serde_json::from_value(json!({
            "target": { "resource": { "group": "", "version": "v1", "plural": "pods" }, "namespace": "shop", "name": "web-1" },
            "remotePort": 8080
        }))
        .unwrap();
        let destination = Destination {
            api: Api::namespaced(client, "shop"),
            namespace: "shop".into(),
            pod: Some(("web-1".into(), 8080)),
            ready: true,
            repick: None,
            follow: None,
        };
        let info = start(&forwards, "kind".into(), request, destination)
            .await
            .unwrap();
        assert_eq!(info.id, 1);
        assert_eq!(info.address, "127.0.0.1");
        assert_ne!(info.local_port, 0);
        assert_eq!(forwards.locked().list(), std::slice::from_ref(&info));

        // A connection reaches the forward; the fake cluster refuses the stream, and its reason
        // is what the forward shows.
        let _socket = TcpStream::connect(("127.0.0.1", info.local_port)).await.unwrap();
        for _ in 0..100 {
            if forwards.locked().list()[0].error.is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let failed = forwards.locked().list().remove(0);
        assert_eq!(failed.error.as_deref(), Some("no upgrade"));
        assert_eq!(failed.connections, 0);
        assert_eq!(failed.total_connections, 1);

        forwards.locked().stop(info.id).unwrap();
        assert!(forwards.locked().list().is_empty());
        assert!(matches!(forwards.locked().stop(info.id), Err(Error::NotFound(_))));
    }
}
