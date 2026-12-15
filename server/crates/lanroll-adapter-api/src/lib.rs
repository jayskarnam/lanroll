//! The interface every Lanroll NAS adapter implements.
//!
//! An adapter answers NAS-specific questions (where can photos be stored,
//! is this folder exposed by a file share, how does the admin sign in) so the
//! core server never contains brand-specific code. See `docs/NAS_ADAPTERS.md`.
#![forbid(unsafe_code)]

use std::fmt;
use std::net::IpAddr;
use std::path::{Path, PathBuf};

use ipnet::IpNet;

pub mod conformance;

/// Errors an adapter can report.
#[derive(Debug, thiserror::Error)]
pub enum AdapterError {
    /// The folder is reachable through a file share. Lanroll must refuse to use it.
    #[error("the folder is exposed by a file share ({share})")]
    Shared {
        /// Which share exposes it (for example `smb:photos`).
        share: String,
    },
    /// The adapter could not tell whether the folder is shared. Treated as unsafe.
    #[error("could not verify that the folder is not shared: {0}")]
    CannotVerify(String),
    /// Ownership or permissions are not what Lanroll requires.
    #[error("unsafe permissions: {0}")]
    Permissions(String),
    /// A configuration value is missing or invalid.
    #[error("invalid adapter configuration: {0}")]
    Config(String),
    /// An operating-system error.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// The unprivileged account that owns the photo store and runs the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceAccount {
    /// Account name, for messages only.
    pub name: String,
    /// Numeric user id.
    pub uid: u32,
    /// Numeric group id.
    pub gid: u32,
}

/// Checks admin-page sign-ins against the NAS's own admin accounts where possible.
pub trait AdminAuthenticator: Send + Sync {
    /// Returns `Ok(true)` only for a valid admin. Must not log the password.
    fn verify(&self, username: &str, password: &str) -> Result<bool, AdapterError>;
}

/// Everything Lanroll needs to know about one kind of NAS.
pub trait NasAdapter: Send + Sync {
    /// Short, stable id: `generic`, `synology`, `qnap`, ...
    fn id(&self) -> &'static str;
    /// True if the server is running on this kind of NAS.
    fn detect(&self) -> Result<bool, AdapterError>;
    /// Folders the user may choose for the photo store.
    fn storage_candidates(&self) -> Result<Vec<PathBuf>, AdapterError>;
    /// Creates or finds the unprivileged account that owns the store.
    fn ensure_service_account(&self) -> Result<ServiceAccount, AdapterError>;
    /// Makes `path` owned by `account` with permissions `0700`.
    fn secure_store(&self, path: &Path, account: &ServiceAccount) -> Result<(), AdapterError>;
    /// Fails if `path`, a folder above it, or a folder inside it is exposed by a
    /// file share. If it cannot tell, it must fail with [`AdapterError::CannotVerify`].
    fn verify_not_shared(&self, path: &Path) -> Result<(), AdapterError>;
    /// How the admin page signs in.
    fn admin_auth(&self) -> Box<dyn AdminAuthenticator>;
    /// The home network(s) the server accepts connections from.
    fn lan_subnets(&self) -> Result<Vec<IpNet>, AdapterError>;
}

impl fmt::Debug for dyn NasAdapter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "NasAdapter({})", self.id())
    }
}

/// True for networks that can only exist inside a home or on this machine:
/// RFC 1918, carrier-grade NAT is excluded, IPv6 unique-local, link-local and loopback.
pub fn is_local_network(net: &IpNet) -> bool {
    match net.network() {
        IpAddr::V4(a) => {
            let prefix_ok = net.prefix_len() >= 8;
            prefix_ok && (a.is_private() || a.is_loopback() || a.is_link_local())
        }
        IpAddr::V6(a) => {
            let seg = a.segments()[0];
            let unique_local = (seg & 0xfe00) == 0xfc00 && net.prefix_len() >= 7;
            let link_local = (seg & 0xffc0) == 0xfe80 && net.prefix_len() >= 10;
            unique_local || link_local || a.is_loopback()
        }
    }
}

/// Selects the adapter to use: the forced id if given, otherwise the first that
/// detects its NAS. Adapters are tried in order, so put `generic` last.
pub fn select_adapter(
    adapters: Vec<Box<dyn NasAdapter>>,
    forced: Option<&str>,
) -> Result<Box<dyn NasAdapter>, AdapterError> {
    if let Some(id) = forced {
        return adapters
            .into_iter()
            .find(|a| a.id() == id)
            .ok_or_else(|| AdapterError::Config(format!("unknown adapter `{id}`")));
    }
    for adapter in adapters {
        if adapter.detect()? {
            return Ok(adapter);
        }
    }
    Err(AdapterError::Config("no adapter detected this NAS".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        id: &'static str,
        detects: bool,
    }

    impl NasAdapter for Fake {
        fn id(&self) -> &'static str {
            self.id
        }
        fn detect(&self) -> Result<bool, AdapterError> {
            Ok(self.detects)
        }
        fn storage_candidates(&self) -> Result<Vec<PathBuf>, AdapterError> {
            Ok(vec![])
        }
        fn ensure_service_account(&self) -> Result<ServiceAccount, AdapterError> {
            Err(AdapterError::Config("unused".into()))
        }
        fn secure_store(&self, _: &Path, _: &ServiceAccount) -> Result<(), AdapterError> {
            Ok(())
        }
        fn verify_not_shared(&self, _: &Path) -> Result<(), AdapterError> {
            Ok(())
        }
        fn admin_auth(&self) -> Box<dyn AdminAuthenticator> {
            struct No;
            impl AdminAuthenticator for No {
                fn verify(&self, _: &str, _: &str) -> Result<bool, AdapterError> {
                    Ok(false)
                }
            }
            Box::new(No)
        }
        fn lan_subnets(&self) -> Result<Vec<IpNet>, AdapterError> {
            Ok(vec![])
        }
    }

    fn net(s: &str) -> IpNet {
        s.parse().unwrap_or_else(|_| panic!("bad net {s}"))
    }

    #[test]
    fn local_networks_are_recognised() {
        for ok in [
            "192.168.1.0/24",
            "10.0.0.0/8",
            "172.16.0.0/12",
            "127.0.0.0/8",
            "169.254.0.0/16",
            "fd00::/8",
            "fe80::/10",
            "::1/128",
        ] {
            assert!(is_local_network(&net(ok)), "{ok} should be local");
        }
    }

    #[test]
    fn public_and_too_wide_networks_are_rejected() {
        for bad in ["0.0.0.0/0", "8.8.8.0/24", "100.64.0.0/10", "::/0", "2001:db8::/32", "fc00::/6", "10.0.0.0/7"] {
            assert!(!is_local_network(&net(bad)), "{bad} should not be local");
        }
    }

    #[test]
    fn select_prefers_first_detected_adapter() {
        let adapters: Vec<Box<dyn NasAdapter>> = vec![
            Box::new(Fake { id: "synology", detects: false }),
            Box::new(Fake { id: "qnap", detects: true }),
            Box::new(Fake { id: "generic", detects: true }),
        ];
        let chosen = select_adapter(adapters, None).map(|a| a.id());
        assert_eq!(chosen.ok(), Some("qnap"));
    }

    #[test]
    fn select_honours_forced_id_and_rejects_unknown() {
        let make = || -> Vec<Box<dyn NasAdapter>> { vec![Box::new(Fake { id: "generic", detects: false })] };
        assert_eq!(select_adapter(make(), Some("generic")).map(|a| a.id()).ok(), Some("generic"));
        assert!(matches!(select_adapter(make(), Some("nope")), Err(AdapterError::Config(_))));
        assert!(matches!(select_adapter(make(), None), Err(AdapterError::Config(_))));
    }

    #[test]
    fn debug_and_errors_render() {
        let a: Box<dyn NasAdapter> = Box::new(Fake { id: "x", detects: true });
        assert_eq!(format!("{a:?}"), "NasAdapter(x)");
        assert!(a.ensure_service_account().is_err());
        assert!(a.storage_candidates().is_ok_and(|v| v.is_empty()));
        assert!(a.lan_subnets().is_ok());
        assert!(a.verify_not_shared(Path::new("/")).is_ok());
        let acct = ServiceAccount { name: "n".into(), uid: 1, gid: 1 };
        assert!(a.secure_store(Path::new("/"), &acct).is_ok());
        assert!(matches!(a.admin_auth().verify("a", "b"), Ok(false)));
        let msgs = [
            AdapterError::Shared { share: "smb:x".into() }.to_string(),
            AdapterError::CannotVerify("y".into()).to_string(),
            AdapterError::Permissions("z".into()).to_string(),
            AdapterError::Io(std::io::Error::other("w")).to_string(),
        ];
        assert!(msgs[0].contains("smb:x") && msgs[1].contains('y') && msgs[2].contains('z'));
        assert!(msgs[3].contains('w'));
    }
}
