//! Normalizes inert procedure titles. No storage or path access.

/// Surrounding whitespace is trimmed, but control characters are rejected even
/// at the edges. At most 512 raw bytes and 80 bytes after trimming.
pub fn normalize_title(raw: &str) -> Result<&str, &'static str> {
    if raw.len() > 512 || raw.chars().any(char::is_control) {
        return Err("invalid title text");
    }
    let title = raw.trim();
    if title.is_empty()
        || title.len() > 80
        || title.starts_with('.')
        || title.ends_with('.')
        || title.contains("..")
        || title.contains(['/', '\\', ':'])
    {
        return Err("title must be bounded and not resemble a path");
    }
    Ok(title)
}

/// Checks at most 100 supplied titles using trimmed Unicode lowercase.
pub fn title_collision(candidate: &str, existing: &[&str]) -> Result<bool, &'static str> {
    if existing.len() > 100 {
        return Err("more than 100 titles");
    }
    let candidate = normalize_title(candidate)?.to_lowercase();
    let mut collision = false;
    for title in existing {
        collision |= normalize_title(title)?.to_lowercase() == candidate;
    }
    Ok(collision)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_and_bounds_utf8_without_splitting() {
        assert_eq!(normalize_title("  Résumé v1.2  "), Ok("Résumé v1.2"));
        assert_eq!(
            normalize_title(&format!("  {}   ", "é".repeat(40)))
                .unwrap()
                .len(),
            80
        );
        assert!(normalize_title(&"é".repeat(41)).is_err());
        assert!(normalize_title(&" ".repeat(513)).is_err());
    }

    #[test]
    fn rejects_path_like_controls_and_blank_titles() {
        for title in [
            "", "  ", ".", "..", ".hidden", "foo..bar", "x.", "x/y", r"x\y", "C:temp", "\tx",
        ] {
            assert!(normalize_title(title).is_err(), "{title:?}");
        }
    }

    #[test]
    fn collision_is_case_insensitive_but_still_validates_all_inputs() {
        assert_eq!(title_collision(" résumé ", &["RÉSUMÉ", "Plan"]), Ok(true));
        assert_eq!(title_collision("Résumé", &["RESUME"]), Ok(false));
        assert!(title_collision("Plan", &["plan", "bad\n"]).is_err());
        assert!(title_collision("Plan", &["Plan"; 101]).is_err());
    }
}
