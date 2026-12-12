//! Inert PDF export status. Coverage is never proof of shaped or rendered text.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfFormat {
    StandardFont,
    Unicode,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageCount {
    Unknown,
    Estimated(u16),
    Observed(u16),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coverage {
    NotChecked,
    NoMissingReported,
    MissingGlyphs(u32),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportState {
    Planned,
    Blocked,
    Failed,
    Produced,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExportPreview {
    pub format: PdfFormat,
    pub pages: PageCount,
    pub coverage: Coverage,
    pub state: ExportState,
}

pub fn export_preview(preview: ExportPreview) -> Result<ExportPreview, &'static str> {
    if matches!(preview.pages, PageCount::Estimated(n) | PageCount::Observed(n) if !(1..=1024).contains(&n))
        || matches!(preview.coverage, Coverage::MissingGlyphs(n) if !(1..=65_536).contains(&n))
    {
        return Err("invalid PDF evidence counts");
    }
    if preview.state == ExportState::Produced
        && (!matches!(preview.pages, PageCount::Observed(_))
            || matches!(preview.coverage, Coverage::MissingGlyphs(_))
            || (preview.format == PdfFormat::Unicode && preview.coverage == Coverage::NotChecked))
    {
        return Err("produced PDF lacks page or applicable glyph evidence");
    }
    Ok(preview)
}

#[cfg(test)]
mod tests {
    use super::*;
    const PREVIEW: ExportPreview = ExportPreview {
        format: PdfFormat::Unicode,
        pages: PageCount::Estimated(3),
        coverage: Coverage::MissingGlyphs(2),
        state: ExportState::Blocked,
    };
    #[test]
    fn retains_missing_glyph_count_and_unobserved_pages() {
        assert_eq!(export_preview(PREVIEW), Ok(PREVIEW));
        let unknown = ExportPreview {
            pages: PageCount::Unknown,
            coverage: Coverage::NotChecked,
            state: ExportState::Planned,
            ..PREVIEW
        };
        assert_eq!(export_preview(unknown), Ok(unknown));
    }
    #[test]
    fn demands_observation_and_coverage_for_a_produced_unicode_pdf() {
        let result = ExportPreview {
            pages: PageCount::Observed(3),
            coverage: Coverage::NoMissingReported,
            state: ExportState::Produced,
            ..PREVIEW
        };
        assert_eq!(export_preview(result), Ok(result));
        assert!(
            export_preview(ExportPreview {
                coverage: Coverage::NotChecked,
                ..result
            })
            .is_err()
        );
        assert!(
            export_preview(ExportPreview {
                pages: PageCount::Estimated(3),
                ..result
            })
            .is_err()
        );
        assert!(
            export_preview(ExportPreview {
                coverage: Coverage::MissingGlyphs(0),
                ..PREVIEW
            })
            .is_err()
        );
    }
}
