//! Who sent a request.

use std::sync::Arc;

use kubri_core::Person;

/// Who sent a request: the session, and the person signed in with it or the device it came
/// from. Sign-in puts it on every request it lets through.
#[derive(Clone, Default)]
pub struct Caller {
    pub session: Option<String>,
    pub person: Option<Person>,
    /// The ID token to pass on, when Kubri does.
    pub token: Option<Arc<str>>,
    /// The name of the remote device the request came from.
    pub device: Option<String>,
}
