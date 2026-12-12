//! Render retained header-read receipt metadata, never the temporary inbox rows.
use crate::browser_observation_revision::is_sha256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub owner: i64,
    pub grant_id: i64,
    pub review_id: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Receipt<'a> {
    pub key: Key,
    pub count: u8,
    pub digest: &'a str,
    pub more_not_fetched: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiptCard<'a> {
    Missing,
    Observed(Receipt<'a>),
}

pub fn header_receipt_card(
    expected: Key,
    r: Option<Receipt<'_>>,
) -> Result<ReceiptCard<'_>, &'static str> {
    if expected.owner < 0 || expected.grant_id <= 0 || expected.review_id <= 0 {
        return Err("invalid receipt scope");
    }
    let Some(r) = r else {
        return Ok(ReceiptCard::Missing);
    };
    if r.key != expected || r.count > 5 || !is_sha256(r.digest) {
        return Err("malformed or mismatched inbox receipt");
    }
    Ok(ReceiptCard::Observed(r))
}

#[cfg(test)]
mod tests {
    use super::*;
    const K: Key = Key {
        owner: 0,
        grant_id: 1,
        review_id: 2,
    };
    const R: Receipt<'_> = Receipt {
        key: K,
        count: 0,
        more_not_fetched: true,
        digest: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    };
    #[test]
    fn separates_empty_result_and_missing_receipt() {
        assert_eq!(
            header_receipt_card(K, Some(R)),
            Ok(ReceiptCard::Observed(R))
        );
        assert_eq!(header_receipt_card(K, None), Ok(ReceiptCard::Missing));
    }
    #[test]
    fn rejects_bad_digest_count_and_scope() {
        assert!(header_receipt_card(K, Some(Receipt { count: 6, ..R })).is_err());
        assert!(
            header_receipt_card(
                K,
                Some(Receipt {
                    digest: "invalid",
                    ..R
                })
            )
            .is_err()
        );
        assert!(header_receipt_card(Key { owner: 1, ..K }, Some(R)).is_err());
    }
}
