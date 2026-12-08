//! The TLS crypto provider for the HTTP clients outside kube.

/// Makes ring the process's TLS provider, unless one is set already.
///
/// kube brings ring, and reqwest uses whatever provider the process has.
pub fn install_provider() {
    #[expect(
        deprecated,
        reason = "ring has no post-quantum key exchange; aws-lc would add a C build on every platform"
    )]
    let _ = rustls::crypto::ring::default_provider().install_default();
}
