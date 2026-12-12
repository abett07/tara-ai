//! Validate a recorded one-use consent binding. The caller must load and
//! consume the authoritative unused receipt atomically before any effect.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsentAction {
    Connect,
    Refresh,
    Disconnect,
    ChangeScopes,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConsentBinding<'a> {
    pub provider: &'a str,
    pub config_revision: i64,
    pub owner_agent: i64,
    pub action: ConsentAction,
    pub request_id: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConsentReceipt<'a> {
    pub binding: ConsentBinding<'a>,
    pub receipt_id: i64,
    pub approved: bool,
    pub consumed: bool,
    pub issued_at: i64,
    pub expires_at: i64,
}

pub fn validate_consent(
    expected: ConsentBinding<'_>,
    receipt: ConsentReceipt<'_>,
    now: i64,
) -> Result<(), &'static str> {
    let b = receipt.binding;
    if b != expected
        || b.provider.is_empty()
        || b.provider.len() > 64
        || !b
            .provider
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
        || b.config_revision <= 0
        || b.owner_agent < 0
        || b.request_id <= 0
        || receipt.receipt_id <= 0
    {
        return Err("consent does not match the exact request");
    }
    if receipt.consumed
        || !receipt.approved
        || receipt.issued_at < 0
        || now < receipt.issued_at
        || now >= receipt.expires_at
    {
        return Err("consent is denied, consumed, or outside its validity window");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const B: ConsentBinding<'_> = ConsentBinding {
        provider: "calendar",
        config_revision: 3,
        owner_agent: 0,
        action: ConsentAction::ChangeScopes,
        request_id: 9,
    };
    const R: ConsentReceipt<'_> = ConsentReceipt {
        binding: B,
        receipt_id: 7,
        approved: true,
        consumed: false,
        issued_at: 10,
        expires_at: 20,
    };
    #[test]
    fn validates_exact_unconsumed_snapshot_and_expiry_edges() {
        assert_eq!(validate_consent(B, R, 10), Ok(()));
        assert_eq!(validate_consent(B, R, 19), Ok(()));
        assert!(validate_consent(B, R, 20).is_err());
        assert!(validate_consent(B, R, 9).is_err());
        assert!(
            validate_consent(
                B,
                ConsentReceipt {
                    consumed: true,
                    ..R
                },
                15
            )
            .is_err()
        );
        assert!(
            validate_consent(
                B,
                ConsentReceipt {
                    approved: false,
                    ..R
                },
                15
            )
            .is_err()
        );
    }
    #[test]
    fn rejects_changed_binding_even_when_other_fields_match() {
        for expected in [
            ConsentBinding {
                provider: "other",
                ..B
            },
            ConsentBinding {
                config_revision: 4,
                ..B
            },
            ConsentBinding {
                owner_agent: 1,
                ..B
            },
            ConsentBinding {
                action: ConsentAction::Connect,
                ..B
            },
            ConsentBinding { request_id: 8, ..B },
        ] {
            assert!(validate_consent(expected, R, 15).is_err());
        }
    }
}
