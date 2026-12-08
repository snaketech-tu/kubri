//! The web side of Kubri: the API the UI talks to, the checks every request passes, and the
//! audit log. kubri-server serves it to browsers; the desktop app serves it to the user's
//! approved devices (see [`remote`]).

pub mod api;
pub mod audit;
pub mod caller;
pub mod guard;
pub mod remote;
