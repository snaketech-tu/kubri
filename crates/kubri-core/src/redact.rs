//! What leaves Kubri without its secrets: the values of Secrets for AI agents, and for Explain
//! also environment variables with secret names and anything in text that looks like a token,
//! a password or a private key.

use std::sync::LazyLock;

use base64::Engine;
use regex::{Captures, Regex};
use serde_json::Value;

const LAST_APPLIED: &str = "kubectl.kubernetes.io/last-applied-configuration";

/// Replaces the values of a Secret with a note of their size, keeping the keys.
/// Other objects stay as they are.
pub fn secret(object: &mut Value) {
    if object.get("kind").and_then(Value::as_str) != Some("Secret") {
        return;
    }
    for field in ["data", "stringData"] {
        if let Some(Value::Object(values)) = object.get_mut(field) {
            for value in values.values_mut() {
                let text = value.as_str().unwrap_or_default();
                // `data` holds base64; its size is that of the value, as kubectl describe shows it.
                let size = match field {
                    "data" => base64::engine::general_purpose::STANDARD
                        .decode(text)
                        .map_or(text.len(), |bytes| bytes.len()),
                    _ => text.len(),
                };
                let unit = if size == 1 { "byte" } else { "bytes" };
                *value = Value::String(format!("<hidden, {size} {unit}>"));
            }
        }
    }
    // kubectl apply keeps a copy of the whole Secret here.
    if let Some(Value::Object(annotations)) = object.pointer_mut("/metadata/annotations")
        && let Some(value) = annotations.get_mut(LAST_APPLIED)
    {
        *value = Value::String("<hidden>".into());
    }
}

/// Replaces the values of every Secret within `value`, however deep, as [`secret`] does: an
/// object, a list of them, or a reply that holds objects, such as a change before and after.
/// A `manifest`, YAML as Helm renders it, has the Secrets in it hidden as well.
pub fn secrets_within(value: &mut Value) {
    secret(value);
    match value {
        Value::Object(map) => {
            for (key, value) in map.iter_mut() {
                match value {
                    Value::String(text) if key == "manifest" => {
                        if let Some(hidden) = secrets_in_manifest(text) {
                            *text = hidden;
                        }
                    }
                    _ => secrets_within(value),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(secrets_within),
        _ => {}
    }
}

/// `manifest`, YAML documents as Helm renders them, with the values of its Secrets hidden as
/// [`secret`] hides them, or `None` when it holds no Secret. Other documents stay as they are.
pub fn secrets_in_manifest(manifest: &str) -> Option<String> {
    let mut documents = vec![String::new()];
    for line in manifest.split_inclusive('\n') {
        if line.trim_end() == "---"
            && let Some(last) = documents.last_mut()
            && !last.is_empty()
        {
            documents.push(String::new());
        }
        if let Some(last) = documents.last_mut() {
            last.push_str(line);
        }
    }
    let mut changed = false;
    for document in &mut documents {
        if let Some(hidden) = hidden_document(document) {
            *document = hidden;
            changed = true;
        }
    }
    changed.then(|| documents.concat())
}

/// One YAML document with the values of the Secret in it hidden, or `None` when it is no
/// Secret. One that is a Secret but cannot be read is left out whole.
fn hidden_document(document: &str) -> Option<String> {
    static KIND: LazyLock<Regex> = LazyLock::new(|| pattern(r#"(?m)^kind:\s*["']?Secret["']?\s*$"#));
    if !KIND.is_match(document) {
        return None;
    }
    // The separator and the comments before the object, such as Helm's `# Source:` line.
    let head: String = document
        .split_inclusive('\n')
        .take_while(|line| {
            let line = line.trim();
            line.is_empty() || line == "---" || line.starts_with('#')
        })
        .collect();
    let body = match serde_saphyr::from_str::<Value>(document) {
        Ok(mut object) => {
            secret(&mut object);
            serde_saphyr::to_string(&object).unwrap_or_default()
        }
        Err(_) => String::new(),
    };
    let body = if body.is_empty() {
        "# a Secret, hidden\n".to_owned()
    } else {
        body
    };
    Some(format!("{head}{body}"))
}

/// Whether `text` is what [`secret`] put in place of a value.
pub fn is_hidden(text: &str) -> bool {
    static HIDDEN: LazyLock<Regex> = LazyLock::new(|| pattern(r"^<hidden(, \d+ bytes?)?>$"));
    HIDDEN.is_match(text)
}

/// Whether `object`, a Secret or a change to one, holds a value that [`secret`] hid. Written
/// back, it would replace the real value.
pub fn holds_hidden_value(object: &Value) -> bool {
    let values = ["data", "stringData"]
        .iter()
        .filter_map(|field| object.get(field).and_then(Value::as_object))
        .flat_map(|values| values.values());
    let applied = object
        .pointer("/metadata/annotations")
        .and_then(|a| a.get(LAST_APPLIED));
    values
        .chain(applied)
        .any(|value| value.as_str().is_some_and(is_hidden))
}

/// Removes what only makes the object longer for an agent: `managedFields`.
pub fn noise(object: &mut Value) {
    if let Some(Value::Object(metadata)) = object.get_mut("metadata") {
        metadata.remove("managedFields");
    }
}

/// Words in a name that mark its value as secret.
fn secret_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase().replace(['-', '_', '.'], "");
    [
        "password",
        "passwd",
        "pwd",
        "secret",
        "token",
        "apikey",
        "accesskey",
        "privatekey",
        "credential",
        "auth",
        "dsn",
        "connectionstring",
    ]
    .iter()
    .any(|word| name.contains(word))
}

/// Everything [`secret`] hides, plus the values of environment variables with secret names
/// (anywhere in the object, such as a Deployment's pod template) and the copy kubectl apply
/// keeps of every object.
pub fn for_explain(object: &mut Value) {
    noise(object);
    secret(object);
    if let Some(Value::Object(annotations)) = object.pointer_mut("/metadata/annotations") {
        annotations.remove(LAST_APPLIED);
    }
    hide_env(object);
}

fn hide_env(value: &mut Value) {
    match value {
        Value::Object(map) => {
            if let Some(Value::Array(env)) = map.get_mut("env") {
                for var in env.iter_mut() {
                    let named = var.get("name").and_then(Value::as_str).is_some_and(secret_name);
                    if named && let Some(value) = var.get_mut("value") {
                        *value = Value::String("<hidden>".into());
                    }
                }
            }
            map.values_mut().for_each(hide_env);
        }
        Value::Array(items) => items.iter_mut().for_each(hide_env),
        _ => {}
    }
}

/// Private keys and certificates in PEM form.
static PEM: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"(?s)-----BEGIN ([A-Z0-9 ]*PRIVATE KEY)-----.*?(-----END [A-Z0-9 ]*PRIVATE KEY-----|\z)")
});
/// JSON web tokens, such as service account tokens.
static JWT: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]*"));
/// Credentials after an HTTP authorization scheme.
static SCHEME: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?i)\b(bearer|basic|token)(\s+)[A-Za-z0-9._~+/=-]{8,}"));
/// Keys with a known shape: API keys of model providers, GitHub, Slack, AWS, Google.
static KNOWN: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(sk-[A-Za-z0-9_-]{16,}|gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|xox[abposr]-[A-Za-z0-9-]{10,}|AKIA[0-9A-Z]{16}|AIza[0-9A-Za-z_-]{35})",
    )
});
/// Passwords in URLs: `scheme://user:password@host`.
static URL_PASSWORD: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"([a-zA-Z][a-zA-Z0-9+.-]*://[^\s:/@]+:)[^\s@/]+@"));
/// `name=value`, `name: value` and `"name": "value"` where the name sounds secret.
static ASSIGNED: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"(?i)(["']?[a-z0-9_.-]*(?:password|passwd|pwd|secret|token|api[_-]?key|access[_-]?key|private[_-]?key|credentials?|auth)[a-z0-9_.-]*["']?\s*[:=]\s*)("[^"]*"|'[^']*'|[^\s,;&"'}]+)"#,
    )
});

/// A pattern written above, which the tests below run.
#[expect(
    clippy::unwrap_used,
    reason = "the patterns are fixed and every one is tested"
)]
fn pattern(regex: &str) -> Regex {
    Regex::new(regex).unwrap()
}

/// Hides what looks like a secret in free text, such as log lines or YAML.
pub fn text(input: &str) -> String {
    let out = PEM.replace_all(input, "<hidden $1>");
    let out = JWT.replace_all(&out, "<hidden token>");
    let out = SCHEME.replace_all(&out, "$1$2<hidden>");
    let out = KNOWN.replace_all(&out, "<hidden key>");
    let out = URL_PASSWORD.replace_all(&out, "$1<hidden>@");
    let out = ASSIGNED.replace_all(&out, |c: &Captures| {
        let value = &c[2];
        // Already hidden, an authorization scheme whose credentials [`SCHEME`] hid, or a
        // reference such as `secretKeyRef:` with nothing after it.
        let scheme = ["bearer", "basic", "token"].contains(&value.to_ascii_lowercase().as_str());
        if scheme || value.starts_with("<hidden") || value.trim_matches(['"', '\'']).is_empty() {
            return c[0].to_owned();
        }
        let quote = if value.starts_with('"') {
            "\""
        } else if value.starts_with('\'') {
            "'"
        } else {
            ""
        };
        format!("{}{quote}<hidden>{quote}", &c[1])
    });
    out.into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn hides_secret_values_only() {
        let mut secret_object = json!({
            "kind": "Secret",
            "metadata": { "annotations": { LAST_APPLIED: "{\"data\":{\"password\":\"aHVudGVyMg==\"}}", "team": "shop" } },
            "data": { "password": "aHVudGVyMg==" },
            "stringData": { "token": "abc" }
        });
        secret(&mut secret_object);
        assert_eq!(secret_object["data"]["password"], "<hidden, 7 bytes>");
        assert_eq!(secret_object["stringData"]["token"], "<hidden, 3 bytes>");
        assert_eq!(secret_object["metadata"]["annotations"][LAST_APPLIED], "<hidden>");
        assert_eq!(secret_object["metadata"]["annotations"]["team"], "shop");

        let mut config_map = json!({ "kind": "ConfigMap", "data": { "a": "b" } });
        secret(&mut config_map);
        assert_eq!(config_map["data"]["a"], "b");
    }

    #[test]
    fn hides_the_secrets_of_helm_manifests() {
        let manifest = "---\n# Source: shop/templates/secret.yaml\napiVersion: v1\nkind: Secret\nmetadata:\n  name: db\ndata:\n  password: \"aHVudGVyMg==\"\nstringData:\n  key: |\n    -----BEGIN KEY-----\n    abc\n---\n# Source: shop/templates/cm.yaml\napiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: settings\ndata:\n  kind: Secret\n";
        let hidden = secrets_in_manifest(manifest).unwrap();
        assert!(
            !hidden.contains("aHVudGVyMg") && !hidden.contains("BEGIN KEY"),
            "{hidden}"
        );
        assert!(
            hidden.starts_with("---\n# Source: shop/templates/secret.yaml\n"),
            "{hidden}"
        );
        assert!(
            hidden.contains("<hidden, 7 bytes>") && hidden.contains("name: db"),
            "{hidden}"
        );
        // The ConfigMap stays as it was, byte for byte.
        assert!(hidden.ends_with("---\n# Source: shop/templates/cm.yaml\napiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: settings\ndata:\n  kind: Secret\n"), "{hidden}");
        assert_eq!(secrets_in_manifest("kind: ConfigMap\ndata:\n  a: b\n"), None);
        // A Secret that cannot be read is left out.
        let broken = secrets_in_manifest("kind: Secret\ndata: [unclosed\n").unwrap();
        assert_eq!(broken, "# a Secret, hidden\n");

        let mut reply = json!({ "name": "shop", "manifest": manifest, "values": { "manifest": 1 } });
        secrets_within(&mut reply);
        assert!(!reply["manifest"].as_str().unwrap().contains("aHVudGVyMg"));
        assert_eq!(reply["values"]["manifest"], 1);
    }

    #[test]
    fn hides_secrets_wherever_they_are_and_knows_its_own_marks() {
        let secret_object = json!({ "kind": "Secret", "data": { "password": "aHVudGVyMg==" } });
        let mut reply = json!({
            "before": secret_object, "after": null,
            "items": [{ "after": secret_object }, { "kind": "ConfigMap", "data": { "a": "b" } }],
            // What apply answers names the kind of what it holds.
            "applied": [{ "kind": "Secret", "name": "db", "before": secret_object, "after": secret_object }]
        });
        secrets_within(&mut reply);
        assert_eq!(
            reply["applied"][0]["before"]["data"]["password"],
            "<hidden, 7 bytes>"
        );
        assert_eq!(
            reply["applied"][0]["after"]["data"]["password"],
            "<hidden, 7 bytes>"
        );
        assert_eq!(reply["before"]["data"]["password"], "<hidden, 7 bytes>");
        assert_eq!(
            reply["items"][0]["after"]["data"]["password"],
            "<hidden, 7 bytes>"
        );
        assert_eq!(reply["items"][1]["data"]["a"], "b");

        assert!(holds_hidden_value(&reply["before"]));
        assert!(holds_hidden_value(
            &json!({ "stringData": { "a": "<hidden, 1 byte>" } })
        ));
        assert!(holds_hidden_value(
            &json!({ "metadata": { "annotations": { LAST_APPLIED: "<hidden>" } } })
        ));
        assert!(!holds_hidden_value(&secret_object));
        assert!(!holds_hidden_value(
            &json!({ "data": { "a": "<hidden> or not" } })
        ));
        assert!(!is_hidden("<hidden, many bytes>"));
    }

    #[test]
    fn hides_secret_environment_variables() {
        let mut deployment = json!({
            "kind": "Deployment",
            "metadata": { "annotations": { LAST_APPLIED: "{}" }, "managedFields": [{}] },
            "spec": { "template": { "spec": { "containers": [{ "name": "app", "env": [
                { "name": "DB_PASSWORD", "value": "hunter2" },
                { "name": "LOG_LEVEL", "value": "debug" },
                { "name": "API_TOKEN", "valueFrom": { "secretKeyRef": { "name": "api", "key": "token" } } }
            ] }] } } }
        });
        for_explain(&mut deployment);
        let env = &deployment["spec"]["template"]["spec"]["containers"][0]["env"];
        assert_eq!(env[0]["value"], "<hidden>");
        assert_eq!(env[1]["value"], "debug");
        assert_eq!(env[2]["valueFrom"]["secretKeyRef"]["key"], "token");
        assert!(deployment["metadata"].get("managedFields").is_none());
        assert!(deployment["metadata"]["annotations"].get(LAST_APPLIED).is_none());
    }

    #[test]
    fn hides_secrets_in_text() {
        let cases = [
            (
                "connecting with password=hunter2 to db",
                "connecting with password=<hidden> to db",
            ),
            (
                r#"{"user":"ann","api_key":"abc123"}"#,
                r#"{"user":"ann","api_key":"<hidden>"}"#,
            ),
            ("DB_PASSWORD: 's3cret'", "DB_PASSWORD: '<hidden>'"),
            (
                "Authorization: Bearer abcdefghijklmnop",
                "Authorization: Bearer <hidden>",
            ),
            (
                "postgres://app:hunter2@db:5432/shop",
                "postgres://app:<hidden>@db:5432/shop",
            ),
            (
                "key sk-ant-api03-abcdefghijklmnopqrstuv used",
                "key <hidden key> used",
            ),
            (
                "token eyJhbGciOiJSUzI1NiIs.eyJpc3MiOiJrdWJlcm5ldGVz.c2lnbmF0dXJl",
                "token <hidden token>",
            ),
            (
                "got eyJhbGciOiJSUzI1NiIs.eyJpc3MiOiJrdWJlcm5ldGVz.c2lnbmF0dXJl back",
                "got <hidden token> back",
            ),
            (
                "-----BEGIN RSA PRIVATE KEY-----\nMIIE\n-----END RSA PRIVATE KEY-----",
                "<hidden RSA PRIVATE KEY>",
            ),
            ("secretKeyRef:", "secretKeyRef:"),
            (
                "Back-off restarting failed container app",
                "Back-off restarting failed container app",
            ),
            ("tokens: 3 of 5 used", "tokens: <hidden> of 5 used"),
        ];
        for (input, expected) in cases {
            assert_eq!(text(input), expected, "{input}");
        }
        // Hiding twice changes nothing more.
        let once = text("password=hunter2 Bearer abcdefghijklmnop");
        assert_eq!(text(&once), once);
    }
}
