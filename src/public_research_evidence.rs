//! Assemble provenance for caller-supplied research. Show URLs as display data;
//! neither a cited source nor its excerpt certifies a claim or authorizes fetching.

use crate::browser_destination::{Destination, display_destination};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResearchSource<'a> {
    pub id: i64,
    pub display_url: &'a str,
    pub retrieved_at: i64,
    pub published_at: Option<i64>,
    pub title: &'a str,
    pub excerpt: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResearchClaim<'a> {
    pub id: i64,
    pub text: &'a str,
    pub source_ids: &'a [i64],
}

#[derive(Debug, PartialEq, Eq)]
pub struct EvidenceDraft<'a> {
    pub sources: Vec<ResearchSource<'a>>,
    pub claims: Vec<ResearchClaim<'a>>,
    /// Claims with no supplied citations, not a finding about their truth.
    pub unsupported_claim_ids: Vec<i64>,
}

pub fn assemble_evidence<'a>(
    sources: &[ResearchSource<'a>],
    claims: &[ResearchClaim<'a>],
) -> Result<EvidenceDraft<'a>, &'static str> {
    if sources.len() > 32 || claims.len() > 32 {
        return Err("more than 32 sources or claims");
    }
    let mut source_ids = BTreeSet::new();
    for source in sources {
        if source.id <= 0
            || !source_ids.insert(source.id)
            || source.retrieved_at < 0
            || source
                .published_at
                .is_some_and(|at| at > source.retrieved_at)
            || !valid_text(source.title, 160, false)
            || !valid_text(source.excerpt, 512, true)
        {
            return Err("invalid or duplicate research source");
        }
        validate_display_url(source.display_url)?;
    }
    let mut claim_ids = BTreeSet::new();
    let mut unsupported_claim_ids = Vec::new();
    for claim in claims {
        if claim.id <= 0
            || !claim_ids.insert(claim.id)
            || claim.source_ids.len() > 16
            || !valid_text(claim.text, 512, true)
        {
            return Err("invalid or duplicate claim");
        }
        let mut cited = BTreeSet::new();
        for id in claim.source_ids {
            if !source_ids.contains(id) || !cited.insert(id) {
                return Err("missing or duplicate cited source");
            }
        }
        if cited.is_empty() {
            unsupported_claim_ids.push(claim.id);
        }
    }
    Ok(EvidenceDraft {
        sources: sources.to_vec(),
        claims: claims.to_vec(),
        unsupported_claim_ids,
    })
}

fn valid_text(s: &str, max: usize, multiline: bool) -> bool {
    s.len() <= max
        && !s.trim().is_empty()
        && !s
            .chars()
            .any(|c| c.is_control() && !(multiline && matches!(c, '\n' | '\t')))
}

fn validate_display_url(url: &str) -> Result<(), &'static str> {
    if url.len() > 1024 || !url.is_ascii() {
        return Err("display URL outside bounds");
    }
    let rest = url
        .strip_prefix("https://")
        .ok_or("HTTPS display URL required")?;
    let (authority, tail) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let hostname = authority.strip_suffix(":443").unwrap_or(authority);
    // Reuse the existing host-shape policy. Unlike a browser destination,
    // a provenance string retains the exact path, query and fragment.
    display_destination(Destination {
        hostname,
        port: 443,
        path: "/",
    })?;
    let mut bytes = tail.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let a = bytes
                .next()
                .and_then(|x| char::from(x).to_digit(16))
                .ok_or("invalid URL escape")?;
            let b = bytes
                .next()
                .and_then(|x| char::from(x).to_digit(16))
                .ok_or("invalid URL escape")?;
            if ((a * 16 + b) as u8).is_ascii_control() {
                return Err("escaped URL control character");
            }
        } else if !(byte.is_ascii_alphanumeric() || b"/?#[].-_:~!$&'()*+,;=@".contains(&byte)) {
            return Err("invalid display URL byte");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const SOURCE: ResearchSource<'_> = ResearchSource {
        id: 1,
        display_url: "https://Example.org:443/exact%20path?q=x#section",
        retrieved_at: 10,
        published_at: None,
        title: "Original source",
        excerpt: "Quoted passage.\nSecond sentence.",
    };

    #[test]
    fn keeps_explicit_provenance_and_marks_only_uncited_claims() {
        let claims = [
            ResearchClaim {
                id: 5,
                text: "User statement",
                source_ids: &[1],
            },
            ResearchClaim {
                id: 6,
                text: "Uncited statement",
                source_ids: &[],
            },
        ];
        let draft = assemble_evidence(&[SOURCE], &claims).unwrap();
        assert_eq!(draft.sources, [SOURCE]);
        assert_eq!(draft.claims, claims);
        assert_eq!(draft.unsupported_claim_ids, [6]);
    }

    #[test]
    fn rejects_bad_links_duplicate_ids_and_missing_references() {
        let claim = |source_ids| ResearchClaim {
            id: 7,
            text: "Statement",
            source_ids,
        };
        assert!(assemble_evidence(&[SOURCE, SOURCE], &[]).is_err());
        assert!(assemble_evidence(&[SOURCE], &[claim(&[]), claim(&[])]).is_err());
        for refs in [&[2][..], &[1, 1]] {
            assert!(assemble_evidence(&[SOURCE], &[claim(refs)]).is_err());
        }
        for display_url in [
            "http://example.org",
            "https://user@example.org",
            "https://localhost",
            "https://example.org:8443",
            "https://example.org/a%zz",
            "https://example.org/a%0a",
        ] {
            assert!(
                assemble_evidence(
                    &[ResearchSource {
                        display_url,
                        ..SOURCE
                    }],
                    &[]
                )
                .is_err()
            );
        }
        assert!(
            assemble_evidence(
                &[ResearchSource {
                    published_at: Some(11),
                    ..SOURCE
                }],
                &[]
            )
            .is_err()
        );
    }
}
