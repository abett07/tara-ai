//! Validates structured HTTPS destination display data. No DNS or egress grant.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Destination<'a> {
    pub hostname: &'a str,
    pub port: u16,
    pub path: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub struct DisplayDestination<'a> {
    pub origin: String,
    pub path: &'a str,
}

/// Uses a deliberately narrow ASCII DNS/path subset. No percent encoding or
/// Unicode paths; callers must separately verify resolved addresses and policy.
pub fn display_destination(
    destination: Destination<'_>,
) -> Result<DisplayDestination<'_>, &'static str> {
    let Destination {
        hostname,
        port,
        path,
    } = destination;
    if port != 443 || hostname.len() > 253 || !hostname.contains('.') {
        return Err("expected dotted DNS hostname and HTTPS port 443");
    }
    for label in hostname.split('.') {
        let bytes = label.as_bytes();
        if bytes.is_empty()
            || bytes.len() > 63
            || !bytes[0].is_ascii_alphanumeric()
            || !bytes[bytes.len() - 1].is_ascii_alphanumeric()
            || !bytes
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || *b == b'-')
        {
            return Err("invalid DNS label");
        }
    }
    let tld = hostname.rsplit('.').next().unwrap_or_default();
    // A letter-only suffix excludes ordinary and alternate numeric IP spellings.
    if !tld.bytes().all(|b| b.is_ascii_alphabetic()) || tld.eq_ignore_ascii_case("localhost") {
        return Err("non-DNS destination or localhost");
    }
    if path.len() > 2048
        || !path.starts_with('/')
        || path.contains("//")
        || !path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'.' | b'_' | b'~'))
        || path.split('/').any(|segment| matches!(segment, "." | ".."))
    {
        return Err("invalid absolute path");
    }
    Ok(DisplayDestination {
        origin: format!("https://{}", hostname.to_ascii_lowercase()),
        path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const DEST: Destination<'_> = Destination {
        hostname: "Docs.Example.COM",
        port: 443,
        path: "/a/~draft_1.csv",
    };

    #[test]
    fn returns_only_canonical_display_origin_and_absolute_path() {
        let result = display_destination(DEST).unwrap();
        assert_eq!(result.origin, "https://docs.example.com");
        assert_eq!(result.path, "/a/~draft_1.csv");
        assert_eq!(
            display_destination(Destination { path: "/", ..DEST })
                .unwrap()
                .path,
            "/"
        );
    }

    #[test]
    fn rejects_ip_aliases_localhost_credentials_and_malformed_hosts() {
        for hostname in [
            "localhost",
            "a.LOCALHOST",
            "127.0.0.1",
            "127.1",
            "0x7f000001",
            "0x7f.0x0.0x0.0x1",
            "[::1]",
            "user@host.com",
            "example.com:443",
            "https://example.com",
            "exämple.com",
            "example.com.",
            "-bad.example",
            "a..com",
            &format!("{}.com", "a".repeat(64)),
        ] {
            assert!(
                display_destination(Destination { hostname, ..DEST }).is_err(),
                "{hostname}"
            );
        }
        assert!(display_destination(Destination { port: 80, ..DEST }).is_err());
    }

    #[test]
    fn rejects_encoded_delimiters_query_fragment_and_dot_segments() {
        for path in [
            "",
            "relative",
            "//other.example",
            "/a?x",
            "/a#x",
            "/a/../b",
            "/./x",
            "/a%2fb",
            "/%252f",
            "/a\\b",
            "/a\n",
            "/ü",
            &format!("/{}", "a".repeat(2048)),
        ] {
            assert!(
                display_destination(Destination { path, ..DEST }).is_err(),
                "{path:?}"
            );
        }
    }
}
