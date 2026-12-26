//! How Kubri reaches a tool: through the API server's service proxy, or at its URL.

use std::sync::LazyLock;
use std::time::Duration;

use kube::Client;
use serde::Serialize;
use serde_json::Value;

use super::TIMEOUT;
use crate::{Error, Result};

/// How Kubri reaches a tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", tag = "via")]
#[ts(export)]
pub enum Endpoint {
    /// Through the API server's service proxy.
    #[serde(rename_all = "camelCase")]
    Service {
        namespace: String,
        name: String,
        port: u16,
        https: bool,
    },
    /// Straight to a URL, from the settings.
    #[serde(rename_all = "camelCase")]
    Url {
        url: String,
        /// The Service the cluster's Ingress for the URL's host sends it to. Kubri asks it,
        /// through the API server, when the URL does not answer, such as when the Ingress wants
        /// a client certificate. The browser still opens the URL.
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        behind: Option<Box<Endpoint>>,
    },
}

impl Endpoint {
    /// A URL from the settings. One that names a Service in the cluster, like
    /// `http://prometheus.monitoring.svc:9090`, goes through the service proxy.
    pub(crate) fn from_url(url: &str) -> Result<Self, String> {
        let parsed = reqwest::Url::parse(url).map_err(|e| format!("`{url}` is not a URL ({e})"))?;
        let https = match parsed.scheme() {
            "http" => false,
            "https" => true,
            other => {
                return Err(format!(
                    "`{url}` must start with http:// or https://, not {other}://"
                ));
            }
        };
        let host = parsed.host_str().unwrap_or_default();
        let service = host
            .strip_suffix(".svc.cluster.local")
            .or_else(|| host.strip_suffix(".svc"))
            .and_then(|rest| rest.split_once('.'))
            .filter(|(name, namespace)| {
                !name.is_empty() && !namespace.is_empty() && !namespace.contains('.')
            });
        Ok(match service {
            Some((name, namespace)) if parsed.path() == "/" || parsed.path().is_empty() => {
                Endpoint::Service {
                    namespace: namespace.to_owned(),
                    name: name.to_owned(),
                    port: parsed.port_or_known_default().unwrap_or(80),
                    https,
                }
            }
            _ => Endpoint::Url {
                url: url.trim_end_matches('/').to_owned(),
                behind: None,
            },
        })
    }

    /// Where it is, for people: `monitoring/prometheus:9090` or the URL.
    pub fn label(&self) -> String {
        match self {
            Endpoint::Service {
                namespace,
                name,
                port,
                ..
            } => format!("{namespace}/{name}:{port}"),
            Endpoint::Url { url, .. } => url.clone(),
        }
    }

    /// The path of the API server's proxy to the Service, with the path and query after it.
    fn proxy_path(namespace: &str, name: &str, port: u16, https: bool, path: &str) -> String {
        let scheme = if https { "https:" } else { "" };
        format!("/api/v1/namespaces/{namespace}/services/{scheme}{name}:{port}/proxy{path}")
    }

    /// GETs `path` (with its query) and returns the body. `token` goes only to URLs: the
    /// service proxy uses the Authorization header for the API server.
    pub(crate) async fn get(&self, client: &Client, path: &str, token: Option<&str>) -> Result<String> {
        self.fetch(client, path, token).await.map(|(text, _)| text)
    }

    /// Like `get`, and for a Service the scheme that answered when it was not the one expected:
    /// `Some(true)` for HTTPS, `Some(false)` for plain HTTP.
    pub(crate) async fn fetch(
        &self,
        client: &Client,
        path: &str,
        token: Option<&str>,
    ) -> Result<(String, Option<bool>)> {
        match self {
            Endpoint::Service { https, .. } => self
                .through_proxy_either(client, path, *https)
                .await
                .map_err(|failure| failure.error),
            Endpoint::Url { url, behind } => match direct(url, path, token).await {
                Ok(text) => Ok((text, None)),
                Err(err) => match behind.as_deref() {
                    Some(service @ Endpoint::Service { https, .. }) => service
                        .through_proxy_either(client, path, *https)
                        .await
                        .map(|(text, _)| (text, None))
                        // The URL's own error says best why it does not answer.
                        .map_err(|_| err),
                    _ => Err(err),
                },
            },
        }
    }

    /// GETs `path` of a Service through the API server's service proxy over HTTPS or not, and
    /// over the other scheme when the answer shows that the first was wrong: a server that
    /// speaks TLS answers plain HTTP with 400 ("Client sent an HTTP request to an HTTPS
    /// server"), and the API server cannot do a TLS handshake with one that speaks plain HTTP.
    /// With the scheme that answered when it was the other one.
    async fn through_proxy_either(
        &self,
        client: &Client,
        path: &str,
        https: bool,
    ) -> std::result::Result<(String, Option<bool>), ProxyFailure> {
        let first = match self.through_proxy(client, path, https).await {
            Ok(text) => return Ok((text, None)),
            Err(first) => first,
        };
        let wrong = if https {
            first.plain
        } else {
            first.status == Some(400)
        };
        if !wrong {
            return Err(first);
        }
        match self.through_proxy(client, path, !https).await {
            Ok(text) => Ok((text, Some(!https))),
            // It answered over the other scheme too, such as that it wants a client
            // certificate, which says more than the first answer.
            Err(again) if again.status.is_some() && !again.plain => Err(again),
            // A 400 of its own, from a server that speaks plain HTTP.
            Err(_) => Err(first),
        }
    }

    /// GETs `path` of a Service through the API server's service proxy.
    async fn through_proxy(
        &self,
        client: &Client,
        path: &str,
        https: bool,
    ) -> std::result::Result<String, ProxyFailure> {
        let fail = |status: Option<u16>, message: String| ProxyFailure {
            status,
            plain: false,
            error: Error::Integration(message),
        };
        let Endpoint::Service {
            namespace,
            name,
            port,
            ..
        } = self
        else {
            return Err(ProxyFailure {
                status: None,
                plain: false,
                error: Error::Unsupported(format!("{} is not a Service", self.label())),
            });
        };
        let uri = Self::proxy_path(namespace, name, *port, https, path);
        let request = http::Request::get(uri)
            .header(http::header::ACCEPT, "application/json")
            .body(Vec::new())
            .map_err(|e| ProxyFailure {
                status: None,
                plain: false,
                error: Error::Unsupported(e.to_string()),
            })?;
        let call = client.request_text(request);
        match tokio::time::timeout(TIMEOUT, call).await {
            Ok(Ok(text)) => Ok(text),
            Ok(Err(kube::Error::Api(status))) if status.message.contains("no endpoints available") => {
                Err(fail(None, format!("{} has no ready pod to answer", self.label())))
            }
            Ok(Err(kube::Error::Api(status))) if wants_certificate(&status.message) => {
                Err(fail(Some(status.code), no_certificate(&self.label())))
            }
            Ok(Err(kube::Error::Api(status))) => Err(ProxyFailure {
                plain: https && speaks_plain(&status.message),
                ..fail(
                    Some(status.code),
                    format!(
                        "{} answered {} through the API server: {}",
                        self.label(),
                        status.code,
                        short(&status.message)
                    ),
                )
            }),
            Ok(Err(err)) => Err(fail(None, format!("{}: {}", self.label(), Error::from(err)))),
            Err(_) => Err(fail(None, format!("{} did not answer in time", self.label()))),
        }
    }

    pub(crate) async fn get_json(&self, client: &Client, path: &str, token: Option<&str>) -> Result<Value> {
        let text = self.get(client, path, token).await?;
        serde_json::from_str(&text).map_err(|_| {
            Error::Integration(format!(
                "{} did not answer with JSON: {}",
                self.label(),
                short(&text)
            ))
        })
    }
}

/// GETs `path` of a URL, with `token` if there is one.
async fn direct(url: &str, path: &str, token: Option<&str>) -> Result<String> {
    let http = CLIENT.as_ref().map_err(|e| Error::Integration(e.clone()))?;
    let mut request = http
        .get(format!("{url}{path}"))
        .header("Accept", "application/json");
    if let Some(token) = token.filter(|t| !t.is_empty()) {
        request = request.bearer_auth(token);
    }
    let failed = |e: reqwest::Error| {
        let message = reqwest_message(&e);
        Error::Integration(if wants_certificate(&message) {
            no_certificate(url)
        } else {
            format!("{url}: {message}")
        })
    };
    let response = request.send().await.map_err(failed)?;
    let status = response.status();
    let text = response.text().await.map_err(failed)?;
    if !status.is_success() {
        if wants_certificate(&text) {
            return Err(Error::Integration(no_certificate(url)));
        }
        // A sign-in Kubri cannot give: the browser has its own.
        if matches!(status.as_u16(), 401 | 403) && token.is_none_or(str::is_empty) {
            return Err(Error::Integration(no_sign_in(url)));
        }
        return Err(Error::Integration(format!(
            "{url} answered {}: {}",
            status.as_u16(),
            short(&text)
        )));
    }
    Ok(text)
}

/// Whether an answer or error says that a client certificate was missing: nginx's "400 No
/// required SSL certificate was sent", or the TLS alert "certificate required".
fn wants_certificate(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    text.contains("no required ssl certificate")
        || text.contains("certificaterequired")
        || text.contains("certificate required")
}

/// How the messages of a tool only the browser can reach end.
const BROWSER_STILL_OPENS: &str = "; your browser can still open it";

/// Why a tool behind a client certificate does not answer Kubri.
fn no_certificate(label: &str) -> String {
    format!("{label} asks for a client certificate, which Kubri does not send{BROWSER_STILL_OPENS}")
}

/// Why a tool that wants a sign-in does not answer Kubri, which has no token for it.
fn no_sign_in(label: &str) -> String {
    format!("{label} asks for a sign-in, which Kubri does not have{BROWSER_STILL_OPENS}")
}

/// Why only the browser reaches a tool, which is up: it has what Kubri lacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum BrowserOnly {
    /// The tool wants a client certificate, which Kubri does not send.
    Certificate,
    /// The tool wants a sign-in; a token in the settings lets Kubri in.
    SignIn,
}

/// Whether `error` says that only the browser reaches the tool, and why, rather than that the
/// tool is down.
pub(super) fn browser_only(error: &str) -> Option<BrowserOnly> {
    if error.ends_with(&no_certificate("")) {
        Some(BrowserOnly::Certificate)
    } else if error.ends_with(&no_sign_in("")) {
        Some(BrowserOnly::SignIn)
    } else {
        None
    }
}

/// Why a GET through the API server's service proxy failed.
struct ProxyFailure {
    /// The status the API server answered with, if it answered.
    status: Option<u16>,
    /// The API server tried HTTPS, and the Service answered in plain HTTP.
    plain: bool,
    error: Error,
}

/// Whether the API server's error says that it tried TLS with a server that speaks plain HTTP:
/// "error trying to reach service: tls: first record does not look like a TLS handshake".
fn speaks_plain(message: &str) -> bool {
    let message = message.to_ascii_lowercase();
    message.contains("first record does not look like a tls handshake")
        || message.contains("server gave http response to https client")
}

static CLIENT: LazyLock<std::result::Result<reqwest::Client, String>> = LazyLock::new(|| {
    crate::tls::install_provider();
    reqwest::Client::builder()
        .timeout(TIMEOUT)
        .connect_timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())
});

fn reqwest_message(err: &reqwest::Error) -> String {
    let mut message = err.to_string();
    let mut source = std::error::Error::source(err);
    while let Some(cause) = source {
        message = format!("{message}: {cause}");
        source = cause.source();
    }
    message
}

/// The first line of an answer, cut short.
fn short(text: &str) -> String {
    let line = text.trim().lines().next().unwrap_or_default();
    if line.chars().count() > 200 {
        format!("{}…", line.chars().take(200).collect::<String>())
    } else {
        line.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Integration, IntegrationSettings, Integrations, OFF, probe};
    use super::*;
    use crate::Locked;

    /// What the API server answers when it tries TLS with a Service that speaks plain HTTP.
    const NOT_TLS: &str = r#"{"kind":"Status","apiVersion":"v1","metadata":{},"status":"Failure","message":"error trying to reach service: tls: first record does not look like a TLS handshake","reason":"ServiceUnavailable","code":503}"#;

    #[test]
    fn urls_naming_services_use_the_proxy() {
        assert_eq!(
            Endpoint::from_url("http://prometheus.monitoring.svc:9090").unwrap(),
            Endpoint::Service {
                namespace: "monitoring".into(),
                name: "prometheus".into(),
                port: 9090,
                https: false
            }
        );
        assert_eq!(
            Endpoint::from_url("https://grafana.ops.svc.cluster.local")
                .unwrap()
                .label(),
            "ops/grafana:443"
        );
        assert_eq!(
            Endpoint::from_url("https://grafana.example.com/").unwrap(),
            Endpoint::Url {
                url: "https://grafana.example.com".into(),
                behind: None,
            }
        );
        assert!(Endpoint::from_url("grafana.example.com").is_err());
        assert!(Endpoint::from_url("ftp://x").is_err());
        let settings = IntegrationSettings {
            prometheus: " OFF ".into(),
            grafana: "https://g.example.com/".into(),
            ..Default::default()
        }
        .normalized()
        .unwrap();
        assert_eq!(settings.prometheus, OFF);
        assert_eq!(settings.grafana, "https://g.example.com");
    }

    #[tokio::test]
    async fn asks_a_service_over_https_when_plain_http_fails() {
        let (client, log) = crate::testing::client(|r| {
            if r.uri.contains("/services/https:grafana:80/") {
                (200, r#"{"version":"11.3.0"}"#.into())
            } else {
                (400, "Client sent an HTTP request to an HTTPS server.".into())
            }
        });
        let endpoint = Endpoint::Service {
            namespace: "ops".into(),
            name: "grafana".into(),
            port: 80,
            https: false,
        };
        let (text, scheme) = endpoint.fetch(&client, "/api/health", None).await.unwrap();
        assert_eq!(scheme, Some(true));
        assert!(text.contains("11.3.0"));
        assert_eq!(log.locked().len(), 2);

        let mut found = Integrations {
            items: vec![Integration {
                id: "grafana".into(),
                name: "Grafana".into(),
                endpoint: Some(endpoint),
                source: "found".into(),
                version: None,
                error: None,
                browser_only: None,
                logs_source: None,
            }],
        };
        probe(&client, &mut found, None).await;
        let item = &found.items[0];
        assert_eq!(item.version.as_deref(), Some("11.3.0"));
        assert!(matches!(
            item.endpoint,
            Some(Endpoint::Service { https: true, .. })
        ));
    }

    #[tokio::test]
    async fn asks_a_service_over_plain_http_when_it_speaks_no_tls() {
        // Port 443 is taken for HTTPS, but the pod behind it speaks plain HTTP.
        let (client, log) = crate::testing::client(|r| {
            if r.uri.contains("/services/https:") {
                (503, NOT_TLS.into())
            } else {
                (200, r#"{"version":"11.3.0"}"#.into())
            }
        });
        let endpoint = Endpoint::Service {
            namespace: "ops".into(),
            name: "grafana".into(),
            port: 443,
            https: true,
        };
        let (text, scheme) = endpoint.fetch(&client, "/api/health", None).await.unwrap();
        assert_eq!(scheme, Some(false));
        assert!(text.contains("11.3.0"));
        assert_eq!(log.locked().len(), 2);

        let mut found = Integrations {
            items: vec![Integration {
                id: "grafana".into(),
                name: "Grafana".into(),
                endpoint: Some(endpoint),
                source: "found".into(),
                version: None,
                error: None,
                browser_only: None,
                logs_source: None,
            }],
        };
        probe(&client, &mut found, None).await;
        assert!(matches!(
            found.items[0].endpoint,
            Some(Endpoint::Service { https: false, .. })
        ));
    }

    #[tokio::test]
    async fn keeps_the_400_of_a_service_that_speaks_plain_http() {
        // Prometheus refusing a query: the answer over HTTPS fails the handshake, so the
        // query's own error is the one that counts.
        let (client, log) = crate::testing::client(|r| {
            if r.uri.contains("/services/https:") {
                (503, NOT_TLS.into())
            } else {
                (
                    400,
                    r#"{"status":"error","errorType":"bad_data","error":"parse error"}"#.into(),
                )
            }
        });
        let endpoint = Endpoint::Service {
            namespace: "ops".into(),
            name: "prometheus".into(),
            port: 9090,
            https: false,
        };
        let err = endpoint
            .get(&client, "/api/v1/query?query=up(", None)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("parse error"), "{err}");
        assert!(!err.to_string().contains("TLS"), "{err}");
        assert_eq!(log.locked().len(), 2);
    }

    #[tokio::test]
    async fn says_when_a_client_certificate_is_wanted() {
        // A TLS sidecar that wants a client certificate, on a port taken for plain HTTP.
        let (client, log) = crate::testing::client(|r| {
            let body = if r.uri.contains("/services/https:") {
                "<html>\n<head><title>400 No required SSL certificate was sent</title></head>"
            } else {
                "<html>\n<head><title>400 The plain HTTP request was sent to HTTPS port</title></head>"
            };
            (400, body.into())
        });
        let endpoint = Endpoint::Service {
            namespace: "ops".into(),
            name: "grafana".into(),
            port: 80,
            https: false,
        };
        let err = endpoint.get(&client, "/api/health", None).await.unwrap_err();
        assert_eq!(
            err.to_string(),
            "ops/grafana:80 asks for a client certificate, which Kubri does not send; your browser can still open it"
        );
        assert_eq!(log.locked().len(), 2);
    }

    /// A server that answers every request as nginx does without a client certificate.
    async fn nginx_wanting_a_certificate() -> String {
        answering(
            "400 Bad Request",
            "<html><head><title>400 No required SSL certificate was sent</title></head></html>",
        )
        .await
    }

    /// A server that answers every request with `status` and `body`.
    async fn answering(status: &'static str, body: &'static str) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut buffer = [0u8; 4096];
                    let _ = socket.read(&mut buffer).await;
                    let answer = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = socket.write_all(answer.as_bytes()).await;
                });
            }
        });
        format!("http://{address}")
    }

    #[tokio::test]
    async fn asks_the_service_behind_the_ingress_when_the_url_wants_a_certificate() {
        let url = nginx_wanting_a_certificate().await;
        let (client, log) = crate::testing::client(|r| {
            assert!(
                r.uri
                    .starts_with("/api/v1/namespaces/ops/services/grafana:80/proxy/api/health")
            );
            (200, r#"{"version":"11.3.0"}"#.into())
        });
        let alone = Endpoint::Url {
            url: url.clone(),
            behind: None,
        };
        let err = alone.get(&client, "/api/health", None).await.unwrap_err();
        assert_eq!(
            err.to_string(),
            format!(
                "{url} asks for a client certificate, which Kubri does not send; your browser can still open it"
            )
        );
        let behind = Endpoint::Url {
            url,
            behind: Some(Box::new(Endpoint::Service {
                namespace: "ops".into(),
                name: "grafana".into(),
                port: 80,
                https: false,
            })),
        };
        let text = behind.get(&client, "/api/health", None).await.unwrap();
        assert!(text.contains("11.3.0"));
        assert_eq!(log.locked().len(), 1);
    }

    #[tokio::test]
    async fn a_grafana_only_the_browser_reaches_is_not_called_down() {
        let (client, _) = crate::testing::client(|_| (500, String::new()));
        let grafana = |url: String| Integrations {
            items: vec![Integration {
                id: "grafana".into(),
                name: "Grafana".into(),
                endpoint: Some(Endpoint::Url { url, behind: None }),
                source: "settings".into(),
                version: None,
                error: None,
                browser_only: None,
                logs_source: None,
            }],
        };
        let mut found = grafana(nginx_wanting_a_certificate().await);
        probe(&client, &mut found, None).await;
        assert_eq!(
            found.items[0].browser_only,
            Some(BrowserOnly::Certificate),
            "{:?}",
            found.items[0].error
        );

        let sign_in = answering("401 Unauthorized", r#"{"message":"Unauthorized"}"#).await;
        let mut found = grafana(sign_in.clone());
        probe(&client, &mut found, None).await;
        assert_eq!(found.items[0].browser_only, Some(BrowserOnly::SignIn));
        assert_eq!(
            found.items[0].error.as_deref(),
            Some(
                format!(
                    "{sign_in} asks for a sign-in, which Kubri does not have; your browser can still open it"
                )
                .as_str()
            )
        );
        // A token it refuses is a mistake to fix, not a sign-in only the browser has.
        let mut found = grafana(sign_in);
        probe(&client, &mut found, Some("glsa_wrong")).await;
        assert_eq!(found.items[0].browser_only, None);
        assert!(found.items[0].error.as_deref().unwrap().contains("answered 401"));
    }
}
