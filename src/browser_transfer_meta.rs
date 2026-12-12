//! Validates file-transfer metadata without reading, verifying, or transferring files.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferDirection {
    Upload,
    Download,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransferMetadata<'a> {
    pub source_id: i64,
    pub direction: TransferDirection,
    pub basename: &'a str,
    pub byte_size: u64,
    pub sha256: &'a str,
}

/// The filename extension is checked case-insensitively, the SHA-256 text is
/// strictly lowercase. Metadata validity does not establish file type or digest.
pub fn validate_transfer(meta: &TransferMetadata<'_>) -> Result<(), &'static str> {
    if meta.source_id <= 0 || !(1..=8 * 1024 * 1024).contains(&meta.byte_size) {
        return Err("invalid source ID or byte size");
    }
    let name = meta.basename;
    if name.len() > 120
        || name.trim() != name
        || name.starts_with('.')
        || name.contains("..")
        || name.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*'])
        || name.chars().any(char::is_control)
    {
        return Err("invalid or nonportable basename");
    }
    let (stem, ext) = name
        .rsplit_once('.')
        .ok_or("basename must have an allowed extension")?;
    if stem.trim().is_empty()
        || !matches!(
            ext.to_ascii_lowercase().as_str(),
            "csv" | "txt" | "json" | "md" | "pdf" | "docx" | "png" | "jpg" | "jpeg" | "webp"
        )
    {
        return Err("empty stem or unsupported extension");
    }
    if meta.sha256.len() != 64
        || !meta
            .sha256
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err("expected lowercase 64-hex SHA-256");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const META: TransferMetadata<'_> = TransferMetadata {
        source_id: 1,
        direction: TransferDirection::Upload,
        basename: "Notes résumé.PDF",
        byte_size: 8 * 1024 * 1024,
        sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    };

    #[test]
    fn accepts_both_directions_at_size_boundaries() {
        assert_eq!(validate_transfer(&META), Ok(()));
        let download = TransferMetadata {
            byte_size: 1,
            direction: TransferDirection::Download,
            ..META
        };
        assert_eq!(validate_transfer(&download), Ok(()));
    }

    #[test]
    fn rejects_paths_traversal_controls_and_unsupported_extensions() {
        for basename in [
            "",
            ".pdf",
            "../file.pdf",
            "a..pdf",
            "a/b.pdf",
            "a\\b.pdf",
            "C:file.pdf",
            "a.pdf\n",
            "a.txt.exe",
            &format!("{}.pdf", "é".repeat(59)),
        ] {
            assert!(
                validate_transfer(&TransferMetadata { basename, ..META }).is_err(),
                "{basename:?}"
            );
        }
    }

    #[test]
    fn rejects_invalid_sizes_ids_and_digest_spelling() {
        for byte_size in [0, 8 * 1024 * 1024 + 1] {
            assert!(validate_transfer(&TransferMetadata { byte_size, ..META }).is_err());
        }
        assert!(
            validate_transfer(&TransferMetadata {
                source_id: 0,
                ..META
            })
            .is_err()
        );
        for sha256 in ["", &"a".repeat(63), &"A".repeat(64), &"g".repeat(64)] {
            assert!(validate_transfer(&TransferMetadata { sha256, ..META }).is_err());
        }
    }
}
