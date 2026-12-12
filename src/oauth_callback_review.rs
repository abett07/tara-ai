//! Bind already-validated callback evidence to a scoped pending connector attempt.
//! Not an OAuth parser, token handler, or replacement for the live validator.

use crate::browser_observation_revision::is_sha256;
use std::net::{IpAddr, SocketAddr};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttemptKey {
    pub owner_agent: i64,
    pub connector_id: i64,
    pub config_revision: i64,
    pub attempt_id: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Binding<'a> {
    pub key: AttemptKey,
    pub loopback: SocketAddr,
    pub callback_path: &'a str,
    pub state_sha256: &'a str,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingAttempt<'a> {
    pub binding: Binding<'a>,
    pub issued_at: i64,
    pub expires_at: i64,
    pub pending: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallbackEvidence<'a> {
    pub matched: Binding<'a>,
    pub peer: IpAddr,
    pub observed_at: i64,
}

/// Digest inputs are opaque evidence from the trusted callback adapter.
/// Consume the attempt in the same transaction that rechecks its binding.
pub fn validate_callback_review(
    a: PendingAttempt<'_>,
    e: CallbackEvidence<'_>,
    now: i64,
) -> Result<(), &'static str> {
    let b = a.binding;
    let path = b.callback_path;
    if b.key.owner_agent < 0
        || [b.key.connector_id, b.key.config_revision, b.key.attempt_id]
            .iter()
            .any(|&x| x <= 0)
        || b.loopback.port() == 0
        || !b.loopback.ip().is_loopback()
        || !e.peer.is_loopback()
        || !(2..=128).contains(&path.len())
        || !path.starts_with('/')
        || path[1..].split('/').any(|s| {
            s.is_empty()
                || matches!(s, "." | "..")
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
        })
        || !is_sha256(b.state_sha256)
        || e.matched != b
    {
        return Err("wrong or malformed scoped callback evidence");
    }
    if !a.pending
        || a.issued_at < 0
        || !(a.issued_at..=now).contains(&e.observed_at)
        || now >= a.expires_at
    {
        return Err("callback attempt is closed or outside its time window");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, SocketAddrV4};
    const B: Binding<'_> = Binding {
        key: AttemptKey {
            owner_agent: 0,
            connector_id: 1,
            config_revision: 2,
            attempt_id: 3,
        },
        loopback: SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 1234)),
        callback_path: "/auth/callback",
        state_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    };
    const A: PendingAttempt<'_> = PendingAttempt {
        binding: B,
        issued_at: 1,
        expires_at: 11,
        pending: true,
    };
    const E: CallbackEvidence<'_> = CallbackEvidence {
        matched: B,
        peer: IpAddr::V4(Ipv4Addr::LOCALHOST),
        observed_at: 7,
    };
    #[test]
    fn binds_owner_attempt_endpoint_and_state() {
        assert_eq!(validate_callback_review(A, E, 10), Ok(()));
        let key = AttemptKey {
            owner_agent: 1,
            ..B.key
        };
        for matched in [
            Binding { key, ..B },
            Binding {
                callback_path: "/wrong",
                ..B
            },
            Binding {
                state_sha256: "wrong",
                ..B
            },
        ] {
            assert!(validate_callback_review(A, CallbackEvidence { matched, ..E }, 10).is_err());
        }
    }
    #[test]
    fn rejects_expired_closed_future_or_nonloopback_evidence() {
        assert!(validate_callback_review(A, E, 11).is_err());
        assert!(validate_callback_review(A, E, 6).is_err());
        assert!(
            validate_callback_review(
                PendingAttempt {
                    pending: false,
                    ..A
                },
                E,
                10
            )
            .is_err()
        );
        let peer = IpAddr::V4(Ipv4Addr::UNSPECIFIED);
        assert!(validate_callback_review(A, CallbackEvidence { peer, ..E }, 10).is_err());
    }
}
