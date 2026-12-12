//! Bounded UTF-8 CSV input; first record supplies headers. No I/O.

use std::collections::BTreeSet;
use std::iter::Peekable;
use std::str::Chars;

#[derive(Debug, PartialEq, Eq)]
pub struct CsvTable {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

pub fn parse_csv(input: &str) -> Result<CsvTable, &'static str> {
    if input.len() > 128 * 1024 {
        return Err("CSV exceeds 128 KiB");
    }
    let mut chars = input
        .strip_prefix('\u{feff}')
        .unwrap_or(input)
        .chars()
        .peekable();
    let mut total = 0;
    let headers = record(&mut chars, &mut total)?;
    let mut names = BTreeSet::new();
    for header in &headers {
        if header.trim().is_empty()
            || header.chars().any(char::is_control)
            || !names.insert(header.trim().to_lowercase())
        {
            return Err("headers must be nonempty, printable and unique");
        }
    }

    let mut rows = Vec::new();
    while chars.peek().is_some() {
        if rows.len() == 200 {
            return Err("more than 200 data rows");
        }
        let row = record(&mut chars, &mut total)?;
        if row.len() != headers.len() {
            return Err("ragged CSV record");
        }
        rows.push(row);
    }
    Ok(CsvTable { headers, rows })
}

fn record(chars: &mut Peekable<Chars<'_>>, total: &mut usize) -> Result<Vec<String>, &'static str> {
    let mut fields = Vec::new();
    loop {
        if fields.len() == 16 {
            return Err("more than 16 columns");
        }
        let value = field(chars)?;
        *total = total
            .checked_add(value.len())
            .filter(|&n| n <= 64 * 1024)
            .ok_or("decoded CSV exceeds 64 KiB")?;
        let first = value
            .trim_start_matches(|c: char| c.is_whitespace() || c.is_control() || c == '\u{feff}');
        // Signed finite numbers are literal values, not expressions.
        if first.starts_with(['=', '@', '＝', '＋', '－', '＠'])
            || (first.starts_with(['+', '-'])
                && !first.trim_end().parse::<f64>().is_ok_and(f64::is_finite))
        {
            return Err("formula-like field");
        }
        fields.push(value);
        match chars.next() {
            Some(',') => {}
            None | Some('\n') => return Ok(fields),
            Some('\r') if chars.next_if_eq(&'\n').is_some() => return Ok(fields),
            _ => return Err("expected comma or record terminator"),
        }
    }
}

fn field(chars: &mut Peekable<Chars<'_>>) -> Result<String, &'static str> {
    let quoted = chars.next_if_eq(&'"').is_some();
    let mut out = String::new();
    loop {
        let value = if quoted {
            match chars.next() {
                Some('"') if chars.next_if_eq(&'"').is_some() => '"',
                Some('"') => break,
                Some(c) => c,
                None => return Err("unclosed quoted field"),
            }
        } else {
            match chars.peek() {
                None | Some(',' | '\n' | '\r') => break,
                Some('"') => return Err("quote inside unquoted field"),
                Some(&c) => {
                    chars.next();
                    c
                }
            }
        };
        if out.len() + value.len_utf8() > 1024
            || (value.is_control() && !matches!(value, '\t' | '\r' | '\n'))
        {
            return Err("invalid or overlong field");
        }
        out.push(value);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_delimiters_escaped_quotes_multiline_and_missing() {
        let t =
            parse_csv("\u{feff}name,score,note\r\n\"a, b\",-5,\"é\r\n\"\"hi\"\"\"\nZ,,").unwrap();
        assert_eq!(t.headers, ["name", "score", "note"]);
        assert_eq!(t.rows[0], ["a, b", "-5", "é\r\n\"hi\""]);
        assert_eq!(t.rows[1], ["Z", "", ""]);
        assert!(parse_csv("header\r\n").unwrap().rows.is_empty());
    }

    #[test]
    fn rejects_bad_records_and_formula_like_text() {
        for input in [
            "",
            "a,b\n1",
            "a\n\"unterminated",
            "a\n\"ok\"x",
            "a\nb\"c",
            "a\rb",
            "a,A",
            "a\n\"\t＝1\"",
            "a\n @name",
            "a\n+1+2",
            "a\n\0",
        ] {
            assert!(parse_csv(input).is_err(), "{input:?}");
        }
    }

    #[test]
    fn checks_all_size_limits() {
        assert!(parse_csv(&"x".repeat(128 * 1024 + 1)).is_err());
        assert!(parse_csv(&format!("a\n{}", "é".repeat(513))).is_err());
        assert!(parse_csv(&format!("a\n{}", "x\n".repeat(201))).is_err());
        assert!(parse_csv(&format!("{}z", "x,".repeat(16))).is_err());
        assert!(
            parse_csv(&format!(
                "a\n{}",
                format!("{}\n", "s".repeat(1024)).repeat(64)
            ))
            .is_err()
        );
    }
}
