//! Validate an exact owner/table/revision pin and a supplied native table.
//! The caller obtains the authorized snapshot; this helper never loads it.

use crate::artifact_table::ArtifactTable;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TablePin {
    pub owner_agent: i64,
    pub table_id: i64,
    pub revision: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ReportTableSnapshot<'a> {
    pub pin: TablePin,
    pub table: &'a ArtifactTable,
    pub caption: Option<&'a str>,
}

pub fn validate_snapshot(
    expected: TablePin,
    snapshot: &ReportTableSnapshot<'_>,
) -> Result<(), String> {
    let p = snapshot.pin;
    if p != expected || p.owner_agent < 0 || p.table_id <= 0 || p.revision <= 0 {
        return Err("invalid or stale report table pin".into());
    }
    if snapshot
        .caption
        .is_some_and(|s| s.len() > 320 || s.trim().is_empty() || s.chars().any(char::is_control))
    {
        return Err("invalid report caption".into());
    }
    snapshot.table.validate()
}

#[cfg(test)]
mod tests {
    use super::*;
    const PIN: TablePin = TablePin {
        owner_agent: 0,
        table_id: 7,
        revision: 3,
    };
    fn table() -> ArtifactTable {
        ArtifactTable::new(
            vec!["Label".into(), "Value".into()],
            vec![vec!["Été".into(), "".into()]],
        )
        .unwrap()
    }
    #[test]
    fn checks_pin_and_retains_missing_cells() {
        let table = table();
        let snap = ReportTableSnapshot {
            pin: PIN,
            table: &table,
            caption: Some("Observed text"),
        };
        assert_eq!(validate_snapshot(PIN, &snap), Ok(()));
        assert!(snap.table.rows[0][1].is_empty());
        assert!(validate_snapshot(TablePin { revision: 2, ..PIN }, &snap).is_err());
        assert!(
            validate_snapshot(
                TablePin {
                    owner_agent: 1,
                    ..PIN
                },
                &snap
            )
            .is_err()
        );
    }
    #[test]
    fn rejects_bad_table_shape_size_and_caption() {
        let mut t = table();
        assert!(
            validate_snapshot(
                PIN,
                &ReportTableSnapshot {
                    pin: PIN,
                    table: &t,
                    caption: Some("\tCaption")
                }
            )
            .is_err()
        );
        t.rows[0].pop();
        assert!(
            validate_snapshot(
                PIN,
                &ReportTableSnapshot {
                    pin: PIN,
                    table: &t,
                    caption: None
                }
            )
            .is_err()
        );
        t.rows[0].push("x".repeat(1025));
        assert!(
            validate_snapshot(
                PIN,
                &ReportTableSnapshot {
                    pin: PIN,
                    table: &t,
                    caption: None
                }
            )
            .is_err()
        );
    }
}
