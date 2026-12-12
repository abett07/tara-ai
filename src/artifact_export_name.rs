//! Suggests a local export basename. The caller must still use create-new I/O.

const MAX_NAME_BYTES: usize = 120;

/// Allowlisted lower-case extensions are passed without a leading dot.
/// Rejects dot traversal components before replacing unsafe filename characters.
pub fn suggest_export_name(title: &str, extension: &str) -> Result<String, &'static str> {
    if !matches!(
        extension,
        "csv" | "txt" | "json" | "md" | "pdf" | "odp" | "docx" | "xlsx" | "pptx"
    ) {
        return Err("unsupported extension");
    }
    if title.len() > 1024 {
        return Err("title exceeds 1024 bytes");
    }
    if title
        .split(['/', '\\'])
        .any(|part| matches!(part.trim(), "." | ".."))
    {
        return Err("dot or traversal component");
    }

    let mut stem = String::new();
    let budget = MAX_NAME_BYTES - extension.len() - 2; // dot and optional reserved-name prefix
    let mut has_literal = false;
    for c in title.trim().chars() {
        let unsafe_char = c.is_control()
            || matches!(c, '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*'
            | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}');
        let out = if unsafe_char { '_' } else { c };
        if stem.len() + out.len_utf8() > budget {
            break;
        }
        has_literal |= !unsafe_char && !out.is_whitespace() && out != '.';
        stem.push(out);
    }
    let stem = stem.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if stem.is_empty() || !has_literal {
        return Err("empty filename stem");
    }
    let bare = stem
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let reserved = matches!(
        bare.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        bare.strip_prefix(prefix).is_some_and(|n| {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    });
    Ok(format!(
        "{}{stem}.{extension}",
        if reserved { "_" } else { "" }
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_unsafe_chars_and_keeps_unicode_and_extension() {
        assert_eq!(
            suggest_export_name("Résumé/07\\Q:\t", "csv"),
            Ok("Résumé_07_Q_.csv".into())
        );
        assert_eq!(suggest_export_name("A\nB", "md"), Ok("A_B.md".into()));
        assert_eq!(
            suggest_export_name("NUL.notes", "txt"),
            Ok("_NUL.notes.txt".into())
        );
        let long = suggest_export_name(&"🗂".repeat(100), "json").unwrap();
        assert!(long.len() <= 120 && long.ends_with(".json"));
        assert!(
            long.strip_suffix(".json")
                .unwrap()
                .chars()
                .all(|c| c == '🗂')
        );
    }

    #[test]
    fn rejects_traversal_blank_input_and_arbitrary_extensions() {
        for title in [
            "",
            " ",
            "..",
            "../secret",
            "a\\..\\b",
            "a/./b",
            "////",
            "\0",
        ] {
            assert!(suggest_export_name(title, "csv").is_err(), "{title:?}");
        }
        assert!(suggest_export_name("Plan", "../txt").is_err());
        assert_eq!(suggest_export_name("Plan", "xlsx"), Ok("Plan.xlsx".into()));
        assert!(suggest_export_name("Plan", "exe").is_err());
    }
}
