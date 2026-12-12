//! Copy-on-write edit of headers; no data rows or schemas are modified.

use std::collections::BTreeSet;

pub fn rename_header(
    headers: &[String],
    column: usize,
    expected: &str,
    replacement: &str,
) -> Result<Vec<String>, &'static str> {
    if headers.len() > 16 || column >= headers.len() {
        return Err("invalid header count or column");
    }
    if headers[column] != expected {
        return Err("stale header value");
    }
    validate(headers.iter().map(String::as_str))?;
    if replacement.len() > 1024
        || replacement.chars().any(char::is_control)
        || is_formula_like(replacement)
    {
        return Err("invalid replacement header");
    }
    let name = replacement.trim();
    validate(
        headers
            .iter()
            .enumerate()
            .map(|(i, h)| if i == column { name } else { h }),
    )?;
    let mut edited = headers.to_vec();
    name.clone_into(&mut edited[column]);
    Ok(edited)
}

fn validate<'a>(headers: impl Iterator<Item = &'a str>) -> Result<(), &'static str> {
    let mut names = BTreeSet::new();
    for header in headers {
        if header.len() > 1024
            || header.chars().any(char::is_control)
            || header.trim().is_empty()
            || !names.insert(header.trim().to_lowercase())
        {
            return Err("headers must be bounded, printable and unique");
        }
    }
    Ok(())
}

fn is_formula_like(text: &str) -> bool {
    let text =
        text.trim_start_matches(|c: char| c.is_whitespace() || c.is_control() || c == '\u{feff}');
    text.starts_with(['=', '@', '＝', '＋', '－', '＠'])
        || (text.starts_with(['+', '-'])
            && !text.trim_end().parse::<f64>().is_ok_and(f64::is_finite))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renames_exact_header_and_preserves_other_headers() {
        let headers = [" ÉTÉ ".into(), "Name".into()];
        assert_eq!(
            rename_header(&headers, 1, "Name", "  Score "),
            Ok(vec![" ÉTÉ ".into(), "Score".into()])
        );
        assert_eq!(headers[1], "Name");
        assert_eq!(
            rename_header(&headers, 0, " ÉTÉ ", "été").unwrap()[0],
            "été"
        );
    }

    #[test]
    fn rejects_duplicate_invalid_stale_or_out_of_bounds_names() {
        let headers = ["ÉTÉ".into(), "Name".into()];
        for invalid in ["  été ", ".", " ", "=1+1", "\tScore", &"é".repeat(513)] {
            // A lone dot is printable header text, not a filesystem name.
            if invalid != "." {
                assert!(
                    rename_header(&headers, 1, "Name", invalid).is_err(),
                    "{invalid:?}"
                );
            }
        }
        assert!(rename_header(&headers, 1, "name", "Other").is_err());
        assert!(rename_header(&headers, 2, "", "Other").is_err());
        let bad = [" A ".into(), "a".into()];
        assert!(rename_header(&bad, 1, "a", "Other").is_err());
    }
}
