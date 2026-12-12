//! Validation for inert template metadata; no imports or tool grants.

use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug)]
pub struct TemplateMetadata<'a> {
    pub name: &'a str,
    pub description: &'a str,
    pub tags: &'a [&'a str],
    pub version: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TemplateError {
    InvalidName,
    InvalidDescription,
    InvalidVersion,
    TooManyTags,
    InvalidTag { index: usize },
    DuplicateTag { index: usize },
}

/// Length limits are in UTF-8 bytes. Tags are compared after trimming and
/// Unicode lowercasing; validation does not rewrite the supplied metadata.
pub fn validate_template(template: &TemplateMetadata<'_>) -> Result<(), TemplateError> {
    let valid = |value: &str, max_bytes| {
        value.len() <= max_bytes && !value.trim().is_empty() && !value.chars().any(char::is_control)
    };
    if !valid(template.name, 80) {
        return Err(TemplateError::InvalidName);
    }
    if !valid(template.description, 1024) {
        return Err(TemplateError::InvalidDescription);
    }
    if template.version <= 0 {
        return Err(TemplateError::InvalidVersion);
    }
    if template.tags.len() > 12 {
        return Err(TemplateError::TooManyTags);
    }

    let mut seen = BTreeSet::new();
    for (index, tag) in template.tags.iter().enumerate() {
        if !valid(tag, 40) {
            return Err(TemplateError::InvalidTag { index });
        }
        if !seen.insert(tag.trim().to_lowercase()) {
            return Err(TemplateError::DuplicateTag { index });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: TemplateMetadata<'_> = TemplateMetadata {
        name: "Project brief",
        description: "Metadata for a reusable brief.",
        tags: &["Planning", "Notes"],
        version: 1,
    };

    #[test]
    fn accepts_valid_metadata_and_rejects_case_duplicate() {
        assert_eq!(validate_template(&BASE), Ok(()));
        let tags = ["ÉTÉ", " autre ", " été "];
        assert_eq!(
            validate_template(&TemplateMetadata {
                tags: &tags,
                ..BASE
            }),
            Err(TemplateError::DuplicateTag { index: 2 })
        );
    }

    #[test]
    fn rejects_invalid_name_description_tag_and_version() {
        let long_name = "é".repeat(41);
        let long_description = "d".repeat(1025);
        let long_tag = "🗂".repeat(11);
        for name in [" ", "Line\nBreak", &long_name] {
            assert_eq!(
                validate_template(&TemplateMetadata { name, ..BASE }),
                Err(TemplateError::InvalidName)
            );
        }
        for description in [" ", "Line\0Break", &long_description] {
            assert_eq!(
                validate_template(&TemplateMetadata {
                    description,
                    ..BASE
                }),
                Err(TemplateError::InvalidDescription)
            );
        }
        for tag in [" ", "bad\t", &long_tag] {
            assert_eq!(
                validate_template(&TemplateMetadata {
                    tags: &[tag],
                    ..BASE
                }),
                Err(TemplateError::InvalidTag { index: 0 })
            );
        }
        for version in [0, -1] {
            assert_eq!(
                validate_template(&TemplateMetadata { version, ..BASE }),
                Err(TemplateError::InvalidVersion)
            );
        }
    }

    #[test]
    fn enforces_exact_metadata_limits() {
        let tags = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"];
        let template = TemplateMetadata {
            name: &"é".repeat(40),
            description: &"🗂".repeat(256),
            tags: &tags,
            ..BASE
        };
        assert_eq!(validate_template(&template), Ok(()));
        assert_eq!(
            validate_template(&TemplateMetadata {
                tags: &["t"; 13],
                ..template
            }),
            Err(TemplateError::TooManyTags)
        );
    }
}
