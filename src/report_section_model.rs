//! Report sections reference, but never load, a reviewed local table version.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableSource {
    pub id: i64,
    pub revision: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReportSection<'a> {
    pub heading: &'a str,
    pub text: &'a str,
    pub table: Option<TableSource>,
    pub caption: Option<&'a str>,
}

pub fn validate_report_sections(sections: &[ReportSection<'_>]) -> Result<(), &'static str> {
    if sections.len() > 32 {
        return Err("more than 32 report sections");
    }
    let valid = |s: &str, max, multiline| {
        s.len() <= max
            && !s.trim().is_empty()
            && !s
                .chars()
                .any(|c| c.is_control() && !(multiline && matches!(c, '\n' | '\t')))
    };
    let mut total = 0usize;
    for sec in sections {
        if !valid(sec.heading, 160, false)
            || !valid(sec.text, 8192, true)
            || sec.caption.is_some_and(|s| !valid(s, 320, false))
        {
            return Err("invalid section text");
        }
        if sec.table.is_some_and(|t| t.id <= 0 || t.revision <= 0)
            || (sec.table.is_none() && sec.caption.is_some())
        {
            return Err("invalid table source or unattached caption");
        }
        total += sec.heading.len() + sec.text.len() + sec.caption.map_or(0, str::len);
        if total > 64 * 1024 {
            return Err("report text exceeds 64 KiB");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const SEC: ReportSection<'_> = ReportSection {
        heading: "Résumé",
        text: "Supplied facts\nand notes.",
        table: Some(TableSource { id: 2, revision: 3 }),
        caption: Some("Reviewed table"),
    };
    #[test]
    fn accepts_explicit_pinned_and_text_only_sections() {
        assert_eq!(
            validate_report_sections(&[
                SEC,
                ReportSection {
                    table: None,
                    caption: None,
                    ..SEC
                }
            ]),
            Ok(())
        );
    }
    #[test]
    fn rejects_bad_metadata_and_text_limits() {
        assert!(validate_report_sections(&[ReportSection { table: None, ..SEC }]).is_err());
        for table in [
            TableSource { id: 0, revision: 3 },
            TableSource { id: 2, revision: 0 },
        ] {
            assert!(
                validate_report_sections(&[ReportSection {
                    table: Some(table),
                    ..SEC
                }])
                .is_err()
            );
        }
        assert!(validate_report_sections(&[ReportSection { text: "\0", ..SEC }]).is_err());
        assert!(validate_report_sections(&[SEC; 33]).is_err());
        assert!(
            validate_report_sections(
                &[ReportSection {
                    text: &"x".repeat(8192),
                    ..SEC
                }; 8]
            )
            .is_err()
        );
    }
}
