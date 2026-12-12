//! Present supplied boundary observations. Do not infer browser acceptance.

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Boundary {
    DnsIpPinning,
    Redirects,
    Subresources,
    ServiceWorkers,
    WebSockets,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    LocalFixture,
    External,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Missing,
    Unverified,
    ObservedPass(i64),
    ObservedFailure(i64),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub assessment_id: i64,
    pub scope: Scope,
    pub boundary: Boundary,
    pub status: Status,
}

pub fn boundary_status_card(
    assessment: i64,
    scope: Scope,
    rows: &[Row],
) -> Result<[Row; 5], &'static str> {
    use Boundary::*;
    if assessment <= 0 || rows.len() > 5 {
        return Err("invalid boundary card scope");
    }
    let mut out = [
        DnsIpPinning,
        Redirects,
        Subresources,
        ServiceWorkers,
        WebSockets,
    ]
    .map(|boundary| Row {
        assessment_id: assessment,
        scope,
        boundary,
        status: Status::Missing,
    });
    let mut seen = std::collections::BTreeSet::new();
    for &r in rows {
        if r.assessment_id != assessment
            || r.scope != scope
            || !seen.insert(r.boundary)
            || matches!(r.status, Status::ObservedPass(id) | Status::ObservedFailure(id) if id <= 0)
        {
            return Err("invalid, duplicate, or foreign boundary observation");
        }
        let row = out
            .iter_mut()
            .find(|x| x.boundary == r.boundary)
            .ok_or("unknown boundary")?;
        *row = r;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    const R: Row = Row {
        assessment_id: 1,
        scope: Scope::LocalFixture,
        boundary: Boundary::Subresources,
        status: Status::Unverified,
    };
    #[test]
    fn emits_missing_rows_and_never_elevates_unverified_status() {
        let rows = boundary_status_card(1, R.scope, &[R]).unwrap();
        assert_eq!(rows[2], R);
        assert_eq!(rows[4].status, Status::Missing);
    }
    #[test]
    fn rejects_cross_scope_duplicates_and_unbacked_passes() {
        assert!(boundary_status_card(1, Scope::External, &[R]).is_err());
        assert!(boundary_status_card(1, R.scope, &[R, R]).is_err());
        let bad = Row {
            status: Status::ObservedPass(0),
            ..R
        };
        assert!(boundary_status_card(1, R.scope, &[bad]).is_err());
    }
}
