//! Registration-dependent official read-only consent contracts. No account access.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Gmail,
    Calendar,
    Drive,
    Slack,
}
pub struct Contract {
    pub name: &'static str,
    pub authorize: &'static str,
    pub token: &'static str,
    pub api: &'static str,
    pub scopes: &'static [&'static str],
    pub registration_env: &'static str,
    pub pkce: bool,
    pub broker_required: bool,
}
impl Provider {
    pub fn contract(self) -> Contract {
        match self {
            Self::Gmail => Contract {
                name: "Gmail metadata",
                authorize: "https://accounts.google.com/o/oauth2/v2/auth",
                token: "https://oauth2.googleapis.com/token",
                api: "https://gmail.googleapis.com/gmail/v1/users/me/messages",
                scopes: &["https://www.googleapis.com/auth/gmail.metadata"],
                registration_env: "TARA_GOOGLE_CLIENT_ID",
                pkce: true,
                broker_required: false,
            },
            Self::Calendar => Contract {
                name: "Google Calendar events",
                authorize: "https://accounts.google.com/o/oauth2/v2/auth",
                token: "https://oauth2.googleapis.com/token",
                api: "https://www.googleapis.com/calendar/v3/calendars/primary/events",
                scopes: &["https://www.googleapis.com/auth/calendar.events.owned.readonly"],
                registration_env: "TARA_GOOGLE_CLIENT_ID",
                pkce: true,
                broker_required: false,
            },
            Self::Drive => Contract {
                name: "Google Drive metadata",
                authorize: "https://accounts.google.com/o/oauth2/v2/auth",
                token: "https://oauth2.googleapis.com/token",
                api: "https://www.googleapis.com/drive/v3/files",
                scopes: &["https://www.googleapis.com/auth/drive.metadata.readonly"],
                registration_env: "TARA_GOOGLE_CLIENT_ID",
                pkce: true,
                broker_required: false,
            },
            Self::Slack => Contract {
                name: "Slack identity",
                authorize: "https://slack.com/openid/connect/authorize",
                token: "https://slack.com/api/openid.connect.token",
                api: "https://slack.com/api/openid.connect.userInfo",
                scopes: &["openid", "profile"],
                registration_env: "TARA_SLACK_CLIENT_ID",
                pkce: false,
                broker_required: true,
            },
        }
    }
}
impl Contract {
    pub fn configured(&self) -> bool {
        let id = std::env::var(self.registration_env)
            .ok()
            .is_some_and(|v| !v.is_empty() && v.len() <= 256 && !v.chars().any(char::is_control));
        id && (!self.broker_required
            || std::env::var("TARA_SLACK_TOKEN_BROKER")
                .ok()
                .is_some_and(|v| {
                    reqwest::Url::parse(&v).is_ok_and(|u| {
                        u.scheme() == "https" && u.username().is_empty() && u.password().is_none()
                    })
                }))
    }
    /// Exact response scopes, expiry and revocation fence; never treat token presence as identity.
    pub fn validate_token_contract(
        &self,
        granted: &[&str],
        now: u64,
        expires: u64,
        revoked: bool,
    ) -> Result<(), &'static str> {
        let mut actual = granted.to_vec();
        actual.sort_unstable();
        let mut required = self.scopes.to_vec();
        required.sort_unstable();
        if revoked || actual != required || expires <= now || expires.saturating_sub(now) > 86400 {
            return Err("Unexpected scopes, expiry or revoked grant");
        }
        Ok(())
    }
}
/// Persistent implementations must keep secrets outside SQLite, version control,
/// model context and provider vaults; owner-only no-follow storage, atomic rotation.
/// Authenticated identity and exact grant revision must be verified before use.
pub trait ConnectorSecretVault {
    fn store(
        &mut self,
        binding: &str,
        secret: zeroize::Zeroizing<Vec<u8>>,
        expires: u64,
    ) -> Result<(), ()>;
    fn load(&self, binding: &str, now: u64) -> Result<zeroize::Zeroizing<Vec<u8>>, ()>;
    fn revoke(&mut self, binding: &str) -> Result<(), ()>;
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn official_minimal_scope_and_expiry_contracts_fail_closed() {
        for p in [
            Provider::Gmail,
            Provider::Calendar,
            Provider::Drive,
            Provider::Slack,
        ] {
            let c = p.contract();
            assert!(c.authorize.starts_with("https://"));
            assert!(c.api.starts_with("https://"));
            assert!(c.validate_token_contract(c.scopes, 100, 200, false).is_ok());
            assert!(
                c.validate_token_contract(c.scopes, 100, 100, false)
                    .is_err()
            );
            assert!(c.validate_token_contract(c.scopes, 100, 200, true).is_err());
            assert!(
                c.validate_token_contract(&["write"], 100, 200, false)
                    .is_err()
            );
        }
    }
}
