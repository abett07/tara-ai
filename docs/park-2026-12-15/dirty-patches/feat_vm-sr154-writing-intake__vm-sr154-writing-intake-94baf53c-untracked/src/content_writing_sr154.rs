// SR-154 — Writing articles, scripts, reports and promotional copy
// Standalone reviewed local content-draft lifecycle. No external publishing/sending.
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentKind { Article, Script, Report, PromotionalCopy }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftStatus { Draft, InReview, Approved, Archived }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section { pub heading: String, pub body: String }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentDraft {
    pub id: String,
    pub kind: ContentKind,
    pub title: String,
    pub audience: String,
    pub tone: String,
    pub sections: Vec<Section>,
    pub source_refs: BTreeSet<String>,
    pub status: DraftStatus,
    pub revision: u64,
    pub approved_revision: Option<u64>,
    pub review_note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteError {
    EmptyTitle, EmptyAudience, NoSections, EmptySectionBody,
    UnverifiedClaim(String), StaleRevision { expected: u64, actual: u64 },
    NotInReview, NotApproved, Archived, MissingReviewNote,
}

const CLAIM_WORDS: &[&str] = &["guaranteed", "best in the world", "100% success", "risk-free", "number one", "#1"];

impl ContentDraft {
    pub fn new(id:&str, kind:ContentKind, title:&str, audience:&str, tone:&str, sections:Vec<Section>, source_refs:BTreeSet<String>) -> Result<Self, WriteError> {
        if title.trim().is_empty() { return Err(WriteError::EmptyTitle); }
        if audience.trim().is_empty() { return Err(WriteError::EmptyAudience); }
        if sections.is_empty() { return Err(WriteError::NoSections); }
        if sections.iter().any(|s| s.body.trim().is_empty()) { return Err(WriteError::EmptySectionBody); }
        Ok(Self { id:id.into(), kind, title:title.trim().into(), audience:audience.trim().into(),
            tone: if tone.trim().is_empty() { "neutral".into() } else { tone.trim().into() },
            sections, source_refs, status:DraftStatus::Draft, revision:1, approved_revision:None, review_note:None })
    }
    pub fn word_count(&self) -> usize {
        self.sections.iter().map(|s| s.heading.split_whitespace().count() + s.body.split_whitespace().count()).sum()
    }
    pub fn reading_minutes(&self) -> usize { (self.word_count() + 199) / 200 }
    pub fn unverified_claims(&self) -> Vec<String> {
        let text = self.sections.iter().map(|s| s.body.to_lowercase()).collect::<Vec<_>>().join(" ");
        CLAIM_WORDS.iter().filter(|w| text.contains(**w)).map(|w| w.to_string()).collect()
    }
    pub fn edit_section(&mut self, idx:usize, body:&str, expected_revision:u64) -> Result<(), WriteError> {
        if self.status == DraftStatus::Archived { return Err(WriteError::Archived); }
        if expected_revision != self.revision { return Err(WriteError::StaleRevision{expected:expected_revision, actual:self.revision}); }
        if body.trim().is_empty() { return Err(WriteError::EmptySectionBody); }
        if let Some(s) = self.sections.get_mut(idx) { s.body = body.into(); }
        self.revision += 1;
        self.status = DraftStatus::Draft;
        self.approved_revision = None;
        Ok(())
    }
    pub fn submit_for_review(&mut self) -> Result<(), WriteError> {
        if self.status == DraftStatus::Archived { return Err(WriteError::Archived); }
        // Promotional copy with unverified claims needs a review note before review.
        if self.kind == ContentKind::PromotionalCopy {
            let claims = self.unverified_claims();
            if !claims.is_empty() && self.review_note.as_deref().unwrap_or("").trim().is_empty() {
                return Err(WriteError::UnverifiedClaim(claims[0].clone()));
            }
        }
        self.status = DraftStatus::InReview; Ok(())
    }
    pub fn set_review_note(&mut self, note:&str) {
        if !note.trim().is_empty() { self.review_note = Some(note.trim().into()); }
    }
    pub fn approve(&mut self, expected_revision:u64) -> Result<(), WriteError> {
        if self.status != DraftStatus::InReview { return Err(WriteError::NotInReview); }
        if expected_revision != self.revision { return Err(WriteError::StaleRevision{expected:expected_revision, actual:self.revision}); }
        self.status = DraftStatus::Approved;
        self.approved_revision = Some(self.revision);
        Ok(())
    }
    pub fn archive(&mut self) { self.status = DraftStatus::Archived; }
    pub fn export_markdown(&self) -> Result<String, WriteError> {
        if self.status != DraftStatus::Approved || self.approved_revision != Some(self.revision) {
            return Err(WriteError::NotApproved);
        }
        let mut out = format!("# {}\n\n_Audience: {} · Tone: {} · {} words · ~{} min_\n", self.title, self.audience, self.tone, self.word_count(), self.reading_minutes());
        for s in &self.sections { out.push_str(&format!("\n## {}\n\n{}\n", s.heading, s.body)); }
        if !self.source_refs.is_empty() {
            out.push_str("\n## Sources\n");
            for r in &self.source_refs { out.push_str(&format!("\n- {}", r)); }
            out.push('\n');
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn draft(kind:ContentKind, body:&str) -> ContentDraft {
        ContentDraft::new("d1", kind, "Launch Story", "founders", "warm",
            vec![Section{heading:"Intro".into(), body:body.into()}],
            ["notes/brief.md".to_string()].into_iter().collect()).unwrap()
    }
    #[test] fn creates_article_with_counts() {
        let d = draft(ContentKind::Article, "one two three four");
        assert_eq!(d.status, DraftStatus::Draft); assert!(d.word_count() >= 4); assert_eq!(d.reading_minutes(), 1);
    }
    #[test] fn rejects_empty_title_audience_sections() {
        assert_eq!(ContentDraft::new("x",ContentKind::Report," ","a","t",vec![Section{heading:"h".into(),body:"b".into()}],Default::default()).unwrap_err(), WriteError::EmptyTitle);
        assert_eq!(ContentDraft::new("x",ContentKind::Report,"T"," ","t",vec![Section{heading:"h".into(),body:"b".into()}],Default::default()).unwrap_err(), WriteError::EmptyAudience);
        assert_eq!(ContentDraft::new("x",ContentKind::Report,"T","a","t",vec![],Default::default()).unwrap_err(), WriteError::NoSections);
    }
    #[test] fn script_review_approve_export() {
        let mut d = draft(ContentKind::Script, "HOST: welcome to the show today");
        d.submit_for_review().unwrap(); d.approve(1).unwrap();
        let md = d.export_markdown().unwrap();
        assert!(md.contains("# Launch Story")); assert!(md.contains("Sources"));
    }
    #[test] fn export_denied_before_approval() {
        let d = draft(ContentKind::Report, "findings here");
        assert_eq!(d.export_markdown().unwrap_err(), WriteError::NotApproved);
    }
    #[test] fn stale_revision_edit_and_approve_denied() {
        let mut d = draft(ContentKind::Article, "body text");
        assert!(matches!(d.edit_section(0,"new",99), Err(WriteError::StaleRevision{..})));
        d.submit_for_review().unwrap();
        assert!(matches!(d.approve(99), Err(WriteError::StaleRevision{..})));
    }
    #[test] fn edit_resets_approval() {
        let mut d = draft(ContentKind::Article, "body text");
        d.submit_for_review().unwrap(); d.approve(1).unwrap();
        d.edit_section(0,"revised body",1).unwrap();
        assert_eq!(d.status, DraftStatus::Draft); assert_eq!(d.revision,2);
        assert_eq!(d.export_markdown().unwrap_err(), WriteError::NotApproved);
    }
    #[test] fn promo_unverified_claim_needs_review_note() {
        let mut d = draft(ContentKind::PromotionalCopy, "Guaranteed results, risk-free!");
        assert!(matches!(d.submit_for_review(), Err(WriteError::UnverifiedClaim(_))));
        d.set_review_note("claims checked against offer terms 2026-12-13");
        d.submit_for_review().unwrap(); d.approve(1).unwrap();
        assert!(d.export_markdown().is_ok());
    }
    #[test] fn archived_blocks_edit_and_review() {
        let mut d = draft(ContentKind::Report, "body");
        d.archive();
        assert_eq!(d.edit_section(0,"x",1).unwrap_err(), WriteError::Archived);
        assert_eq!(d.submit_for_review().unwrap_err(), WriteError::Archived);
    }
    #[test] fn approve_requires_review_state() {
        let mut d = draft(ContentKind::Article, "body");
        assert_eq!(d.approve(1).unwrap_err(), WriteError::NotInReview);
    }
}
