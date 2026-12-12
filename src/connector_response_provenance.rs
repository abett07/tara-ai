//! Projects exact recorded connector response provenance. Verified statuses
//! require upstream evidence; this helper neither authenticates nor grants scopes.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResponseIdentity<'a> {
    pub provider: &'a str,
    pub operation: &'a str,
    /// Opaque account identifier, not a credential.
    pub account_id: &'a str,
    pub request_id: &'a str,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observed<'a> {
    Unknown,
    VerifiedSuccess(&'a str),
    VerifiedFailure(&'a str),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResponseReceipt<'a> {
    pub identity: ResponseIdentity<'a>,
    pub recorded_at: i64,
    pub observed: Observed<'a>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResponseStatus {
    MissingReceipt,
    Unknown,
    VerifiedSuccess,
    VerifiedFailure,
}

pub fn response_status(
    expected: ResponseIdentity<'_>,
    requested_at: i64,
    now: i64,
    receipt: Option<ResponseReceipt<'_>>,
) -> Result<ResponseStatus, &'static str> {
    let valid =
        |s: &str, max| s.len() <= max && !s.trim().is_empty() && !s.chars().any(char::is_control);
    if requested_at < 0
        || now < requested_at
        || !valid(expected.provider, 64)
        || !valid(expected.operation, 64)
        || !valid(expected.account_id, 128)
        || !valid(expected.request_id, 128)
    {
        return Err("invalid response identity or time window");
    }
    let Some(receipt) = receipt else {
        return Ok(ResponseStatus::MissingReceipt);
    };
    if receipt.identity != expected || !(requested_at..=now).contains(&receipt.recorded_at) {
        return Err("receipt does not match request identity and time");
    }
    match receipt.observed {
        Observed::Unknown => Ok(ResponseStatus::Unknown),
        Observed::VerifiedSuccess(id) if valid(id, 128) => Ok(ResponseStatus::VerifiedSuccess),
        Observed::VerifiedFailure(id) if valid(id, 128) => Ok(ResponseStatus::VerifiedFailure),
        _ => Err("verified response requires a bounded evidence reference"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: ResponseIdentity<'_> = ResponseIdentity {
        provider: "calendar",
        operation: "read",
        account_id: "fixture-1",
        request_id: "request-7",
    };
    const R: ResponseReceipt<'_> = ResponseReceipt {
        identity: ID,
        recorded_at: 12,
        observed: Observed::Unknown,
    };
    #[test]
    fn distinguishes_missing_unknown_success_and_failure() {
        assert_eq!(
            response_status(ID, 10, 20, None),
            Ok(ResponseStatus::MissingReceipt)
        );
        for (observed, expected) in [
            (Observed::Unknown, ResponseStatus::Unknown),
            (
                Observed::VerifiedSuccess("ref"),
                ResponseStatus::VerifiedSuccess,
            ),
            (
                Observed::VerifiedFailure("ref"),
                ResponseStatus::VerifiedFailure,
            ),
        ] {
            assert_eq!(
                response_status(ID, 10, 20, Some(ResponseReceipt { observed, ..R })),
                Ok(expected)
            );
        }
    }
    #[test]
    fn rejects_wrong_account_request_operation_times_and_evidence() {
        for identity in [
            ResponseIdentity {
                provider: "other",
                ..ID
            },
            ResponseIdentity {
                account_id: "wrong",
                ..ID
            },
            ResponseIdentity {
                request_id: "different",
                ..ID
            },
            ResponseIdentity {
                operation: "write",
                ..ID
            },
        ] {
            assert!(response_status(ID, 10, 20, Some(ResponseReceipt { identity, ..R })).is_err());
        }
        assert!(response_status(ID, 13, 20, Some(R)).is_err());
        assert!(response_status(ID, 10, 11, Some(R)).is_err());
        assert!(
            response_status(
                ID,
                10,
                20,
                Some(ResponseReceipt {
                    observed: Observed::VerifiedSuccess("\t"),
                    ..R
                })
            )
            .is_err()
        );
    }
}
