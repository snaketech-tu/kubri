//! Remote access end to end, with a stand-in for the provider and passkeys made up the way a
//! phone makes them.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use kubri_core::{DeviceAccess, DeviceRights, Kubri};
use kubri_remote::{Account, Exposure, Gate, ProviderKind, Published, Refusal, Sender};
use serde_json::{Value, json};
use tower::ServiceExt;

use super::passkey::tests::{PARTY, TestKey};
use super::passkey::{self, Assertion};
use super::*;
use crate::audit::AuditLog;

pub(super) const HOST: &str = "pc.example.ts.net";
pub(super) const ORIGIN: &str = "https://pc.example.ts.net";
const PHONE: &str = "100.64.0.7";
const PAGE: &str = "<html><body><script>start()</script></body></html>";

/// Lets in requests for [`HOST`] that name their sender in `test-sender`: `own` for one of the
/// user's devices, `internet` for anyone, which only a public address lets in.
pub(super) struct StandIn(pub(super) Exposure);

impl Gate for StandIn {
    fn sender(&self, host: Option<&str>, headers: &HeaderMap) -> Result<Sender, Refusal> {
        if host != Some(HOST) {
            return Err(Refusal::WrongHost);
        }
        match headers.get("test-sender").and_then(|v| v.to_str().ok()) {
            Some("own") => Ok(Sender::OwnDevice {
                login: "me@example.com".into(),
            }),
            Some("internet") if self.0 == Exposure::Public => Ok(Sender::Internet),
            Some("internet") => Err(Refusal::NotPublic),
            _ => Err(Refusal::NotThroughProvider),
        }
    }
}

pub(super) struct Test {
    pub(super) remote: Arc<Remote>,
    app: Router,
    audit: Arc<AuditLog>,
    dir: std::path::PathBuf,
}

impl Drop for Test {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn reach(exposure: Exposure) -> Reach {
    let published = Published {
        provider: ProviderKind::Tailscale,
        exposure,
        url: format!("{ORIGIN}/"),
        account: Account {
            login: "me@example.com".into(),
            host: HOST.into(),
        },
    };
    Reach::new(&published, Arc::new(StandIn(exposure))).unwrap()
}

fn setup(exposure: Exposure) -> Test {
    let test = unpublished();
    test.remote.publish(reach(exposure));
    test
}

/// Remote access before the user starts it.
pub(super) fn unpublished() -> Test {
    let dir = std::env::temp_dir().join(format!("kubri-remote-{}", super::random::<8>()));
    std::fs::create_dir_all(dir.join("_app/immutable")).unwrap();
    std::fs::write(dir.join("index.html"), PAGE).unwrap();
    std::fs::write(dir.join("_app/immutable/start.js"), "start()").unwrap();
    let kubeconfig = kube::config::Kubeconfig::from_yaml(
        "contexts: [{name: kind, context: {cluster: kind, user: kind}}]\ncurrent-context: kind",
    )
    .unwrap();
    let audit = Arc::new(AuditLog::open(None, vec![]).unwrap());
    let remote = Remote::new(Options {
        base: Arc::new(Kubri::from_kubeconfig(kubeconfig)),
        audit: Arc::clone(&audit),
        assets: Arc::new(DirAssets(dir.clone())),
        keys: Keys(Arc::new(|_| None)),
        store: Some(dir.join("remote-devices.json")),
    });
    let app = remote.router();
    Test {
        remote,
        app,
        audit,
        dir,
    }
}

/// A request from one of the user's devices, from Kubri's page.
fn request(method: &str, path: &str) -> axum::http::request::Builder {
    Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, HOST)
        .header(header::ORIGIN, ORIGIN)
        .header("test-sender", "own")
        .header("x-forwarded-for", PHONE)
}

pub(super) struct Reply {
    pub(super) status: StatusCode,
    headers: HeaderMap,
    pub(super) body: Value,
}

impl Test {
    async fn send(&self, request: Request<Body>) -> Reply {
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body = serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into()));
        Reply {
            status,
            headers,
            body,
        }
    }

    async fn post(&self, path: &str, cookie: Option<&str>, body: Value) -> Reply {
        let mut builder = request("POST", path).header(header::CONTENT_TYPE, "application/json");
        if let Some(cookie) = cookie {
            builder = builder.header(header::COOKIE, cookie);
        }
        self.send(builder.body(Body::from(body.to_string())).unwrap())
            .await
    }

    pub(super) async fn get(&self, path: &str, cookie: Option<&str>) -> Reply {
        let mut builder = request("GET", path);
        if let Some(cookie) = cookie {
            builder = builder.header(header::COOKIE, cookie);
        }
        self.send(builder.body(Body::empty()).unwrap()).await
    }

    fn actions(&self) -> Vec<(String, Option<String>, bool)> {
        let mut entries: Vec<_> = self
            .audit
            .visible_to(&crate::caller::Caller::default())
            .into_iter()
            .map(|e| (e.action, e.device, e.ok))
            .collect();
        entries.reverse();
        entries
    }
}

/// A phone with a passkey, added to Kubri.
pub(super) struct Phone {
    key: TestKey,
    id: Vec<u8>,
    user: String,
    cookie: String,
}

fn rights(access: DeviceAccess) -> DeviceRights {
    DeviceRights {
        access,
        contexts: Default::default(),
    }
}

fn session_cookie(reply: &Reply) -> String {
    let set = reply.headers[header::SET_COOKIE].to_str().unwrap();
    set.split(';').next().unwrap().to_owned()
}

fn credential(assertion: &Assertion, user: Option<&str>) -> Value {
    json!({
        "id": passkey::encode(&assertion.id),
        "rawId": passkey::encode(&assertion.id),
        "type": "public-key",
        "response": {
            "clientDataJSON": passkey::encode(&assertion.client_data_json),
            "authenticatorData": passkey::encode(&assertion.authenticator_data),
            "signature": passkey::encode(&assertion.signature),
            "userHandle": user,
        },
    })
}

fn challenge_in(options: &Value) -> Vec<u8> {
    passkey::decode(options["challenge"].as_str().unwrap()).unwrap()
}

/// Pairs a phone the user approves with `access`, as the UI on the phone and the dialog at the
/// computer do.
pub(super) async fn pair(test: &Test, access: DeviceAccess) -> Phone {
    let offer = test.remote.offer_pairing().unwrap();
    let token = offer.url.strip_prefix(&format!("{ORIGIN}/#pair=")).unwrap();
    let asked = test
        .post(
            "/api/remote/pair",
            None,
            json!({ "token": token, "name": "Tolga's iPhone" }),
        )
        .await;
    assert_eq!(asked.status, StatusCode::OK, "{}", asked.body);
    let id = asked.body["id"].as_str().unwrap().to_owned();
    let waiting = test.remote.status().request.unwrap();
    assert_eq!(waiting.code, asked.body["code"].as_str().unwrap());
    assert_eq!(waiting.address.as_deref(), Some(PHONE));
    assert_eq!(
        test.get(&format!("/api/remote/pair/{id}"), None).await.body["state"],
        "waiting"
    );

    let approval = Approval {
        name: "iPhone".into(),
        rights: rights(access),
    };
    test.remote.answer_pairing(&id, Some(approval)).unwrap();
    let approved = test.get(&format!("/api/remote/pair/{id}"), None).await.body;
    assert_eq!(approved["state"], "approved");
    let options = &approved["options"];
    assert_eq!(options["rp"]["id"], HOST);
    assert_eq!(options["authenticatorSelection"]["userVerification"], "required");
    let user = options["user"]["id"].as_str().unwrap().to_owned();

    let key = TestKey::es256();
    let passkey_id = super::random_array::<16>().to_vec();
    let (client_data, attestation) = key.create(PARTY, &challenge_in(options), &passkey_id);
    let credential = json!({
        "rawId": passkey::encode(&passkey_id),
        "response": {
            "clientDataJSON": passkey::encode(&client_data),
            "attestationObject": passkey::encode(&attestation),
        },
    });
    let added = test
        .post(
            "/api/remote/register",
            None,
            json!({ "id": id, "credential": credential }),
        )
        .await;
    assert_eq!(added.status, StatusCode::OK, "{}", added.body);
    Phone {
        key,
        id: passkey_id,
        user,
        cookie: session_cookie(&added),
    }
}

impl Phone {
    /// Signs in again with the passkey.
    async fn sign_in(&mut self, test: &Test) -> Reply {
        let options = test.post("/api/remote/challenge", None, json!({})).await.body;
        assert_eq!(options["allowCredentials"], json!([]));
        let assertion = self.key.get(PARTY, &challenge_in(&options), &self.id, 0);
        let reply = test
            .post(
                "/api/remote/sign-in",
                None,
                json!({ "credential": credential(&assertion, Some(&self.user)) }),
            )
            .await;
        if reply.status == StatusCode::OK {
            self.cookie = session_cookie(&reply);
        }
        reply
    }

    /// Sends `body` to `path`, and once more with the passkey's confirmation when asked for it.
    async fn confirmed(&self, test: &Test, path: &str, body: Value) -> (Reply, Reply) {
        let first = test.post(path, Some(&self.cookie), body.clone()).await;
        assert_eq!(first.status, StatusCode::PRECONDITION_REQUIRED, "{}", first.body);
        let header = self.confirmation(&first.body["confirm"]);
        let request = request("POST", path)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &self.cookie)
            .header("kubri-confirm", header)
            .body(Body::from(body.to_string()))
            .unwrap();
        (first.clone(), test.send(request).await)
    }

    fn confirmation(&self, options: &Value) -> String {
        assert_eq!(options["allowCredentials"][0]["id"], passkey::encode(&self.id));
        let assertion = self.key.get(PARTY, &challenge_in(options), &self.id, 0);
        passkey::encode(credential(&assertion, Some(&self.user)).to_string().as_bytes())
    }
}

impl Clone for Reply {
    fn clone(&self) -> Self {
        Reply {
            status: self.status,
            headers: self.headers.clone(),
            body: self.body.clone(),
        }
    }
}

fn scale(replicas: u32) -> Value {
    json!({
        "call": "scale",
        "target": { "resource": { "group": "apps", "version": "v1", "plural": "deployments" },
            "namespace": "shop", "name": "web" },
        "replicas": replicas,
    })
}

#[tokio::test]
async fn lets_in_only_what_came_through_the_provider_from_kubri_s_page() {
    let test = setup(Exposure::Private);
    let ok = test.get("/", None).await;
    assert_eq!(ok.status, StatusCode::OK);
    let csp = ok.headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
    assert!(csp.contains("script-src 'self' 'sha256-"), "{csp}");
    assert!(!csp.contains("script-src 'self' 'unsafe-inline'"), "{csp}");
    assert_eq!(ok.headers[header::STRICT_TRANSPORT_SECURITY], "max-age=31536000");
    assert_eq!(ok.headers[header::X_FRAME_OPTIONS], "DENY");

    let send = |builder: axum::http::request::Builder| builder.body(Body::empty()).unwrap();
    let base = || {
        Request::builder()
            .uri("/api/session")
            .header("x-forwarded-for", PHONE)
    };
    // Another address, no provider, another account's device, the internet on a private address.
    let wrong_host = test
        .send(send(
            base()
                .header(header::HOST, "evil.example")
                .header("test-sender", "own"),
        ))
        .await;
    assert_eq!(wrong_host.status, StatusCode::MISDIRECTED_REQUEST);
    let direct = test.send(send(base().header(header::HOST, HOST))).await;
    assert_eq!(direct.status, StatusCode::FORBIDDEN);
    let internet = test
        .send(send(
            base()
                .header(header::HOST, HOST)
                .header("test-sender", "internet"),
        ))
        .await;
    assert_eq!(internet.status, StatusCode::FORBIDDEN);
    // Refusals carry the headers too.
    assert_eq!(internet.headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");

    // Changes and sockets only from Kubri's page.
    for origin in [
        None,
        Some("https://evil.example"),
        Some("https://pc.example.ts.net:8443"),
    ] {
        let mut post = request("POST", "/api/remote/challenge");
        post.headers_mut().unwrap().remove(header::ORIGIN);
        let mut socket = request("GET", "/api/table").header(header::UPGRADE, "websocket");
        socket.headers_mut().unwrap().remove(header::ORIGIN);
        if let Some(origin) = origin {
            post = post.header(header::ORIGIN, origin);
            socket = socket.header(header::ORIGIN, origin);
        }
        assert_eq!(
            test.send(send(post)).await.status,
            StatusCode::FORBIDDEN,
            "{origin:?}"
        );
        assert_eq!(
            test.send(send(socket)).await.status,
            StatusCode::FORBIDDEN,
            "{origin:?}"
        );
    }

    let session = test.get("/api/session", None).await;
    assert_eq!(
        session.body,
        json!({ "required": true, "signedIn": false, "method": "device",
        "exposure": "private", "device": null })
    );
    assert_eq!(session.headers[header::CACHE_CONTROL], "no-store");
    // Nothing else without signing in.
    for path in [
        "/api/call",
        "/api/snapshot",
        "/api/remote/secrets",
        "/api/remote/terminal",
    ] {
        assert_eq!(
            test.post(path, None, json!({ "call": "contexts" })).await.status,
            StatusCode::UNAUTHORIZED,
            "{path}"
        );
    }

    // Only the provider's proxy on this computer connects.
    let mut from_network = request("GET", "/").body(Body::empty()).unwrap();
    from_network
        .extensions_mut()
        .insert(axum::extract::ConnectInfo(std::net::SocketAddr::from((
            [192, 168, 1, 9],
            50000,
        ))));
    assert_eq!(test.send(from_network).await.status, StatusCode::FORBIDDEN);
    let mut from_here = request("GET", "/").body(Body::empty()).unwrap();
    from_here
        .extensions_mut()
        .insert(axum::extract::ConnectInfo(std::net::SocketAddr::from((
            [127, 0, 0, 1],
            50000,
        ))));
    assert_eq!(test.send(from_here).await.status, StatusCode::OK);

    test.remote.unpublish();
    assert_eq!(test.get("/", None).await.status, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn serves_only_on_this_computer_s_loopback_address() {
    let test = setup(Exposure::Private);
    let outside = tokio::net::TcpListener::bind("0.0.0.0:0").await.unwrap();
    let refused = Arc::clone(&test.remote).serve(outside).await.unwrap_err();
    assert_eq!(refused.to_string(), "remote access listens only on 127.0.0.1");

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(Arc::clone(&test.remote).serve(listener));
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let ask =
        format!("GET /api/session HTTP/1.1\r\nHost: {HOST}\r\ntest-sender: own\r\nConnection: close\r\n\r\n");
    stream.write_all(ask.as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(answer.contains(r#""signedIn":false"#), "{answer}");
    server.abort();
}

#[tokio::test]
async fn serves_the_ui() {
    let test = setup(Exposure::Private);
    for path in ["/", "/index.html", "/pods/shop", "/a/b"] {
        let page = test.get(path, None).await;
        assert_eq!(
            (page.status, page.body.as_str()),
            (StatusCode::OK, Some(PAGE)),
            "{path}"
        );
        assert_eq!(page.headers[header::CACHE_CONTROL], "no-cache");
    }
    let script = test.get("/_app/immutable/start.js", None).await;
    assert_eq!(
        script.headers[header::CONTENT_TYPE],
        "text/javascript; charset=utf-8"
    );
    assert!(
        script.headers[header::CACHE_CONTROL]
            .to_str()
            .unwrap()
            .contains("immutable")
    );
    assert_eq!(test.get("/missing.js", None).await.status, StatusCode::NOT_FOUND);
    assert_eq!(
        test.get("/../remote-devices.json", None).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        test.get("/remote-devices.json", None).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        test.post("/", None, json!({})).await.status,
        StatusCode::METHOD_NOT_ALLOWED
    );
}

#[tokio::test]
async fn pairs_a_device_the_user_approved_and_signs_it_in_with_its_passkey() {
    let test = setup(Exposure::Private);
    let mut phone = pair(&test, DeviceAccess::Change).await;
    assert!(phone.cookie.starts_with("__Host-kubri_remote="));

    let session = test.get("/api/session", Some(&phone.cookie)).await.body;
    assert_eq!(session["signedIn"], true);
    assert_eq!(session["device"]["name"], "iPhone");
    assert_eq!(session["device"]["rights"]["access"], "change");
    assert_eq!(session["device"]["passkey"], passkey::encode(&phone.id));
    let status = test.remote.status();
    assert_eq!((status.devices.len(), status.devices[0].online), (1, true));
    assert!(status.request.is_none() && status.offer.is_none());

    // Signed out, the cookie is worth nothing; the passkey signs in again.
    let out = test.post("/api/logout", Some(&phone.cookie), json!({})).await;
    assert!(
        out.headers[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .contains("Max-Age=0")
    );
    let old = phone.cookie.clone();
    assert_eq!(test.get("/api/session", Some(&old)).await.body["signedIn"], false);
    assert!(!test.remote.status().devices[0].online);
    let again = phone.sign_in(&test).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_ne!(phone.cookie, old);
    let set = again.headers[header::SET_COOKIE].to_str().unwrap();
    for part in ["Path=/", "Secure", "HttpOnly", "SameSite=Strict", "Max-Age=43200"] {
        assert!(set.contains(part), "{set}");
    }
    assert_eq!(
        test.get("/api/session", Some(&phone.cookie)).await.body["signedIn"],
        true
    );
    // A device's Kubri reads like any other.
    let contexts = test
        .post("/api/call", Some(&phone.cookie), json!({ "call": "contexts" }))
        .await;
    assert_eq!(contexts.status, StatusCode::OK);
    assert_eq!(contexts.body["contexts"][0]["name"], "kind");

    // The device is kept for the next start of Kubri.
    let kept = store::Devices::load(Some(test.dir.join("remote-devices.json")));
    assert_eq!(kept.list()[0].device.name, "iPhone");
    let actions = test.actions();
    let names: Vec<_> = actions
        .iter()
        .map(|(a, d, ok)| (a.as_str(), d.as_deref(), *ok))
        .collect();
    assert_eq!(
        names,
        [
            ("pair device", Some("Tolga's iPhone"), true),
            ("approve device", Some("iPhone"), true),
            ("add device", Some("iPhone"), true),
            ("sign in", Some("iPhone"), true),
        ]
    );
}

async fn challenge(test: &Test) -> Vec<u8> {
    challenge_in(&test.post("/api/remote/challenge", None, json!({})).await.body)
}

#[tokio::test]
async fn refuses_passkeys_that_do_not_answer_what_was_asked() {
    let test = setup(Exposure::Private);
    let phone = pair(&test, DeviceAccess::Look).await;
    let sign_in = |assertion: &Assertion, user: Option<&str>| {
        test.post(
            "/api/remote/sign-in",
            None,
            json!({ "credential": credential(assertion, user) }),
        )
    };

    // A challenge Kubri never gave out, one used before, another passkey, another device's handle.
    let made_up = phone.key.get(PARTY, b"made up", &phone.id, 0);
    assert_eq!(sign_in(&made_up, None).await.status, StatusCode::FORBIDDEN);
    let given = challenge(&test).await;
    let good = phone.key.get(PARTY, &given, &phone.id, 0);
    assert_eq!(sign_in(&good, Some(&phone.user)).await.status, StatusCode::OK);
    assert_eq!(
        sign_in(&good, Some(&phone.user)).await.status,
        StatusCode::FORBIDDEN
    );
    let stranger = TestKey::es256().get(PARTY, &challenge(&test).await, &phone.id, 0);
    assert_eq!(sign_in(&stranger, None).await.status, StatusCode::FORBIDDEN);
    let other_user = phone.key.get(PARTY, &challenge(&test).await, &phone.id, 0);
    assert_eq!(
        sign_in(&other_user, Some("someone")).await.status,
        StatusCode::FORBIDDEN
    );
    let unknown = phone.key.get(PARTY, &challenge(&test).await, b"unknown", 0);
    assert_eq!(sign_in(&unknown, None).await.status, StatusCode::FORBIDDEN);

    // An approval that ran out.
    let id = test.remote.status().devices[0].id.clone();
    test.remote
        .state
        .locked()
        .devices
        .update(&id, |d| d.expires_at = 1);
    let late = phone.key.get(PARTY, &challenge(&test).await, &phone.id, 0);
    let refused = sign_in(&late, Some(&phone.user)).await;
    assert_eq!(
        refused.body["error"],
        "the approval of this device has ended; approve it again at the computer"
    );
    // And a session from before it ran out ends.
    assert_eq!(
        test.get("/api/session", Some(&phone.cookie)).await.body["signedIn"],
        false
    );
    test.remote.extend_device(&id).unwrap();
    let extended = phone.key.get(PARTY, &challenge(&test).await, &phone.id, 0);
    assert_eq!(sign_in(&extended, Some(&phone.user)).await.status, StatusCode::OK);
}

#[tokio::test]
async fn every_change_is_confirmed_with_the_passkey_for_exactly_that_change() {
    let test = setup(Exposure::Private);
    let phone = pair(&test, DeviceAccess::Change).await;

    // Confirmed, the call reaches the core, which is not connected here.
    let (asked, done) = phone.confirmed(&test, "/api/call", scale(3)).await;
    assert_eq!(asked.body["error"], "confirm this with your passkey");
    assert_eq!(asked.body["confirm"]["userVerification"], "required");
    assert_eq!(done.status, StatusCode::CONFLICT, "{}", done.body);
    assert!(done.body["error"].as_str().unwrap().contains("not connected"));
    let written = test.actions();
    let (action, device, ok) = written.last().unwrap();
    assert_eq!(
        (action.as_str(), device.as_deref(), *ok),
        ("scale", Some("iPhone"), false)
    );
    let entry = &test.audit.visible_to(&crate::caller::Caller::default())[0];
    assert_eq!(entry.client.as_deref(), Some(PHONE));

    // A confirmation works once, and only for what it confirmed.
    let first = test.post("/api/call", Some(&phone.cookie), scale(3)).await;
    let header = phone.confirmation(&first.body["confirm"]);
    let with = |body: Value, header: &str| {
        request("POST", "/api/call")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &phone.cookie)
            .header("kubri-confirm", header)
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let other = test.send(with(scale(30), &header)).await;
    assert_eq!(other.status, StatusCode::FORBIDDEN);
    assert_eq!(
        other.body["error"],
        "the confirmation was not accepted; try again"
    );
    assert_eq!(
        test.send(with(scale(3), &header)).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        test.send(with(scale(3), "garbage")).await.status,
        StatusCode::FORBIDDEN
    );

    // A dry run of its own changes nothing, so it goes to the core without asking; a `dryRun`
    // sent with another call does not count.
    let dry = json!({ "call": "apply", "objects": [], "dryRun": true });
    assert_eq!(
        test.post("/api/call", Some(&phone.cookie), dry).await.status,
        StatusCode::CONFLICT
    );
    let mut posing = scale(3);
    posing["dryRun"] = true.into();
    assert_eq!(
        test.post("/api/call", Some(&phone.cookie), posing).await.status,
        StatusCode::PRECONDITION_REQUIRED
    );
    // What uses this computer is refused without asking.
    let here = json!({ "call": "addContexts", "text": "", "names": [] });
    let refused = test.post("/api/call", Some(&phone.cookie), here).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        refused.body["error"],
        "this works only at the computer Kubri runs on, not from a remote device"
    );
    // Neither are the routes of the web server that read or change this computer there.
    for path in [
        "/api/snapshot",
        "/api/explain/key",
        "/api/plugins/terminal",
        "/api/terminal/local/open",
    ] {
        let status = test.post(path, Some(&phone.cookie), json!({})).await.status;
        assert!(
            status == StatusCode::NOT_FOUND || status == StatusCode::METHOD_NOT_ALLOWED,
            "{path}: {status}"
        );
    }
}

#[tokio::test]
async fn a_device_that_may_only_look_is_never_asked_to_confirm() {
    let test = setup(Exposure::Private);
    let phone = pair(&test, DeviceAccess::Look).await;
    let refused = test.post("/api/call", Some(&phone.cookie), scale(3)).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(
        refused.body["error"],
        "Kubri is read-only (this device may only look at the clusters), so it does not change the cluster"
    );
    let shell = json!({ "target": { "resource": { "group": "", "version": "v1", "plural": "pods" },
        "namespace": "shop", "name": "web" } });
    let refused = test
        .post("/api/remote/terminal", Some(&phone.cookie), shell)
        .await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
}

#[tokio::test]
async fn secrets_and_shells_are_confirmed_too() {
    let test = setup(Exposure::Private);
    let phone = pair(&test, DeviceAccess::Change).await;
    let session = test.get("/api/session", Some(&phone.cookie)).await.body;
    assert!(session["device"].get("secretsShownUntil").is_none());

    let (_, shown) = phone
        .confirmed(&test, "/api/remote/secrets", json!({ "show": true }))
        .await;
    assert_eq!(shown.status, StatusCode::OK, "{}", shown.body);
    let until = shown.body["secretsShownUntil"].as_u64().unwrap();
    let in_five = store::now_ms() + 5 * 60 * 1000;
    assert!(until <= in_five && until + 5000 > in_five, "{until}");
    let hidden = test
        .post(
            "/api/remote/secrets",
            Some(&phone.cookie),
            json!({ "show": false }),
        )
        .await;
    assert!(hidden.body.get("secretsShownUntil").is_none(), "{}", hidden.body);

    let shell = json!({ "target": { "resource": { "group": "", "version": "v1", "plural": "pods" },
        "namespace": "shop", "name": "web" } });
    let (_, ticket) = phone.confirmed(&test, "/api/remote/terminal", shell).await;
    assert_eq!(ticket.status, StatusCode::OK, "{}", ticket.body);
    assert_eq!(ticket.body["ticket"].as_str().unwrap().len(), 43);
    let actions = test.actions();
    assert!(
        actions
            .iter()
            .any(|(a, d, _)| a == "show secrets" && d.as_deref() == Some("iPhone"))
    );
}

#[tokio::test]
async fn sessions_end_with_the_device_and_the_publication() {
    let test = setup(Exposure::Private);
    let phone = pair(&test, DeviceAccess::Look).await;
    let id = test.remote.status().devices[0].id.clone();
    let mut changes = test.remote.changes();
    test.remote.remove_device(&id).unwrap();
    assert!(changes.has_changed().unwrap());
    changes.mark_unchanged();
    assert_eq!(
        test.get("/api/session", Some(&phone.cookie)).await.body["signedIn"],
        false
    );
    assert!(test.remote.remove_device(&id).is_err());
    assert!(test.remote.status().devices.is_empty());

    let mut phone = pair(&test, DeviceAccess::Look).await;
    test.remote.publish(reach(Exposure::Private));
    assert_eq!(
        test.get("/api/session", Some(&phone.cookie)).await.body["signedIn"],
        false
    );
    assert_eq!(phone.sign_in(&test).await.status, StatusCode::OK);
    test.remote.sign_out_all();
    assert_eq!(
        test.get("/api/session", Some(&phone.cookie)).await.body["signedIn"],
        false
    );
}

#[tokio::test]
async fn a_public_address_lets_in_anyone_to_sign_in_for_ten_minutes() {
    let test = setup(Exposure::Public);
    let mut phone = pair(&test, DeviceAccess::Look).await;
    let from_internet = |path: &str, cookie: &str| {
        Request::builder()
            .uri(path)
            .header(header::HOST, HOST)
            .header("test-sender", "internet")
            .header(header::COOKIE, cookie)
            .body(Body::empty())
            .unwrap()
    };
    assert_eq!(
        test.send(from_internet("/api/session", &phone.cookie)).await.body["exposure"],
        "public"
    );
    let again = phone.sign_in(&test).await;
    assert!(
        again.headers[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .contains("Max-Age=600")
    );
    let session = test.send(from_internet("/api/session", &phone.cookie)).await.body;
    let ends = session["device"]["endsAt"].as_u64().unwrap();
    assert!(ends <= store::now_ms() + 10 * 60 * 1000, "{session}");
}

#[tokio::test]
async fn too_many_failed_tries_make_an_address_wait() {
    let test = setup(Exposure::Private);
    let offer = test.remote.offer_pairing().unwrap();
    let token = offer.url.rsplit('=').next().unwrap().to_owned();
    for _ in 0..10 {
        let wrong = test
            .post("/api/remote/pair", None, json!({ "token": "wrong", "name": "x" }))
            .await;
        assert_eq!(wrong.status, StatusCode::FORBIDDEN);
    }
    let right = json!({ "token": token, "name": "x" });
    assert_eq!(
        test.post("/api/remote/pair", None, right.clone()).await.status,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(
        test.post("/api/remote/challenge", None, json!({})).await.status,
        StatusCode::TOO_MANY_REQUESTS
    );
    // Another address still pairs.
    let elsewhere = request("POST", "/api/remote/pair")
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-forwarded-for", "100.64.0.8")
        .body(Body::from(right.to_string()))
        .unwrap();
    assert_eq!(test.send(elsewhere).await.status, StatusCode::OK);
    let failed = test
        .actions()
        .iter()
        .filter(|(a, _, ok)| a == "pair device" && !ok)
        .count();
    assert_eq!(failed, 10);
}

#[tokio::test]
async fn a_pairing_request_that_was_denied_or_not_answered_adds_nothing() {
    let test = setup(Exposure::Private);
    let offer = test.remote.offer_pairing().unwrap();
    let token = offer.url.rsplit('=').next().unwrap();
    let asked = test
        .post(
            "/api/remote/pair",
            None,
            json!({ "token": token, "name": "phone" }),
        )
        .await;
    let id = asked.body["id"].as_str().unwrap();
    test.remote.answer_pairing(id, None).unwrap();
    assert_eq!(
        test.get(&format!("/api/remote/pair/{id}"), None).await.body["state"],
        "denied"
    );
    let register = json!({ "id": id, "credential": { "rawId": "", "response": { "clientDataJSON": "" } } });
    assert_eq!(
        test.post("/api/remote/register", None, register).await.status,
        StatusCode::FORBIDDEN
    );
    assert!(test.remote.status().devices.is_empty());
    assert_eq!(
        test.get("/api/remote/pair/made-up", None).await.body["state"],
        "expired"
    );
    assert!(test.remote.answer_pairing(id, None).is_err());
}

#[test]
fn reads_the_published_address() {
    let origin = |url: &str| origin_of(url);
    let named = |origin: &str, host: &str| Some((origin.to_owned(), host.to_owned()));
    assert_eq!(origin("https://pc.example.ts.net/"), named(ORIGIN, HOST));
    assert_eq!(origin("https://PC.Example.ts.net:443"), named(ORIGIN, HOST));
    assert_eq!(
        origin("https://pc.example.ts.net:8443/x"),
        named("https://pc.example.ts.net:8443", HOST)
    );
    for wrong in [
        "http://pc.example.ts.net/",
        "https://",
        "https://user@pc.example.ts.net/",
        "https://[::1]/",
        "https://a..b/",
        "https://pc.example.ts.net:/",
        "https://pc.example.ts.net:99999/",
    ] {
        assert_eq!(origin(wrong), None, "{wrong}");
    }
}
