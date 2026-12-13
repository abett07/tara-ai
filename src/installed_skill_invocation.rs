//! Host integration contract for explicitly authorized installed local skills.
//!
//! No interpreter, shell, process launcher, model/provider dispatch, install or
//! activation exists here. The lead must map a reviewed runner to an actual
//! bounded compiled local implementation, persist claim BEFORE calling it and
//! persist the reviewed receipt atomically. A caller-supplied output is not proof
//! that a skill executed. Re-read discovery + durable authority under the host's
//! dispatch lock at each boundary. Do not trust model-supplied registry evidence.
//!
//! Session and invocation state intentionally have no Clone/Deserialize/restore
//! API. Restart discards pending approvals/claims; the host must terminalize
//! persisted pending claims as unknown and deny replay. Receipts are historical
//! data, never an execution capability. Dropping a session revokes its handles.
use super::InstalledSelection;
use crate::skill_metadata::InstalledSkill;
use serde::Serialize;

const MAX_INPUT: usize = 32 * 1024;
const MAX_OUTPUT: usize = 64 * 1024;

pub struct Session {
    nonce: String,
}
impl Session {
    pub fn new() -> Result<Self, &'static str> {
        Ok(Self {
            nonce: crate::native_session_auth::nonce()
                .map_err(|_| "session entropy unavailable")?,
        })
    }
    pub fn preview(
        &self,
        selection: &InstalledSelection,
        input: &str,
        now: u64,
        expires: u64,
    ) -> Result<Invocation, &'static str> {
        if !valid_text(input, MAX_INPUT) || expires <= now || expires - now > 300 {
            return Err("invalid installed invocation bounds");
        }
        Ok(Invocation {
            session: self.nonce.clone(),
            request: Request {
                id: crate::native_session_auth::nonce()
                    .map_err(|_| "invocation entropy unavailable")?,
                selection: selection.clone(),
                input: input.into(),
                expires,
            },
            phase: Phase::Review,
            last_seen: now,
            review_id: None,
            claim: None,
            output: None,
        })
    }
}

fn valid_text(text: &str, max: usize) -> bool {
    !text.trim().is_empty()
        && text.len() <= max
        && !text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}
fn valid_id(text: &str) -> bool {
    valid_text(text, 128) && text.trim() == text && !text.chars().any(char::is_control)
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Request {
    pub id: String,
    pub selection: InstalledSelection,
    pub input: String,
    pub expires: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Phase {
    Review,
    Approved,
    Claimed,
    OutputReview,
    Completed,
    Denied,
    Unknown,
}

pub struct Invocation {
    session: String,
    request: Request,
    phase: Phase,
    last_seen: u64,
    review_id: Option<String>,
    claim: Option<String>,
    output: Option<OutputReview>,
}
/// Only returned once, after exact approval. Host must persist this claim and
/// choose the registered implementation by exact runner identity; never execute
/// command text from SKILL.md or input. No retry on an uncertain outcome.
pub struct Claim {
    nonce: String,
    request: Request,
    instructions: String,
}
impl Claim {
    pub fn request(&self) -> &Request {
        &self.request
    }
    pub fn instructions(&self) -> &str {
        &self.instructions
    }
    pub fn claim_id(&self) -> &str {
        &self.nonce
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OutputReview {
    pub request: Request,
    pub claim_id: String,
    pub invocation_review_id: String,
    pub text: String,
    pub sha256: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Receipt {
    pub output: OutputReview,
    pub output_review_id: String,
    pub completed_at: u64,
}
impl Invocation {
    pub fn request(&self) -> &Request {
        &self.request
    }
    pub fn phase(&self) -> Phase {
        self.phase
    }
    pub fn output_review(&self) -> Option<&OutputReview> {
        (self.phase == Phase::OutputReview)
            .then_some(self.output.as_ref())
            .flatten()
    }
    fn fence(
        &mut self,
        session: &Session,
        current: Option<&InstalledSelection>,
        now: u64,
    ) -> Result<(), &'static str> {
        if matches!(
            self.phase,
            Phase::Completed | Phase::Denied | Phase::Unknown
        ) {
            return Err("terminal installed invocation");
        }
        if self.session != session.nonce
            || current != Some(&self.request.selection)
            || now < self.last_seen
            || now >= self.request.expires
        {
            self.deny();
            return Err("installed invocation authority stale, expired or revoked");
        }
        self.last_seen = now;
        Ok(())
    }
    /// Approval must come from the host's authenticated explicit user review,
    /// never from skill instructions, model output or provider authorization.
    pub fn approve(
        &mut self,
        session: &Session,
        current: Option<&InstalledSelection>,
        exact: &Request,
        review_id: &str,
        now: u64,
    ) -> Result<(), &'static str> {
        self.fence(session, current, now)?;
        if self.phase != Phase::Review || exact != &self.request || !valid_id(review_id) {
            return Err("exact installed invocation review required");
        }
        self.review_id = Some(review_id.into());
        self.phase = Phase::Approved;
        Ok(())
    }
    pub fn claim(
        &mut self,
        session: &Session,
        current: Option<&InstalledSelection>,
        fresh: &InstalledSkill,
        now: u64,
    ) -> Result<Claim, &'static str> {
        self.fence(session, current, now)?;
        if self.phase != Phase::Approved {
            return Err("installed invocation is not approved");
        }
        if fresh.identity() != self.request.selection.identity() {
            self.deny();
            return Err("installed skill changed");
        }
        let nonce = crate::native_session_auth::nonce().map_err(|_| "claim entropy unavailable")?;
        self.claim = Some(nonce.clone());
        self.phase = Phase::Claimed;
        Ok(Claim {
            nonce,
            request: self.request.clone(),
            instructions: fresh.instructions().into(),
        })
    }
    /// Receives output only from the trusted registered local executor. This
    /// stages exact text for separate review; it does not certify execution.
    pub fn record_output(
        &mut self,
        session: &Session,
        current: Option<&InstalledSelection>,
        claim: &Claim,
        output: &str,
        now: u64,
    ) -> Result<(), &'static str> {
        self.fence(session, current, now)?;
        if self.phase != Phase::Claimed
            || self.claim.as_deref() != Some(&claim.nonce)
            || claim.request != self.request
        {
            return Err("wrong or consumed installed claim");
        }
        if !valid_text(output, MAX_OUTPUT) {
            self.deny();
            return Err("invalid installed skill output");
        }
        self.output = Some(OutputReview {
            request: self.request.clone(),
            claim_id: claim.nonce.clone(),
            invocation_review_id: self.review_id.clone().ok_or("missing invocation review")?,
            text: output.into(),
            sha256: crate::benchmark_store::sha(output.as_bytes()),
        });
        self.phase = Phase::OutputReview;
        Ok(())
    }
    pub fn accept_output(
        &mut self,
        session: &Session,
        current: Option<&InstalledSelection>,
        exact: &OutputReview,
        review_id: &str,
        now: u64,
    ) -> Result<Receipt, &'static str> {
        self.fence(session, current, now)?;
        if self.phase != Phase::OutputReview
            || self.output.as_ref() != Some(exact)
            || !valid_id(review_id)
        {
            return Err("exact installed output review required");
        }
        self.phase = Phase::Completed;
        Ok(Receipt {
            output: exact.clone(),
            output_review_id: review_id.into(),
            completed_at: now,
        })
    }
    /// Revocation is terminal even if identical authority is later regranted.
    /// After claim, uncertainty cannot become success or be automatically retried.
    pub fn deny(&mut self) {
        if !matches!(
            self.phase,
            Phase::Completed | Phase::Denied | Phase::Unknown
        ) {
            self.phase = if matches!(self.phase, Phase::Claimed | Phase::OutputReview) {
                Phase::Unknown
            } else {
                Phase::Denied
            };
            self.output = None;
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::skill_metadata::{self, InstalledRegistration};
    use crate::skill_selection::{InstalledSupport, LocalSkillRunner, select_installed};
    use std::path::PathBuf;

    struct Fixture {
        root: PathBuf,
        registration: InstalledRegistration,
        runner: LocalSkillRunner,
    }
    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!(
                "tara-installed-skill-{}",
                crate::native_session_auth::nonce().unwrap()
            ));
            std::fs::create_dir(&root).unwrap();
            std::fs::create_dir(root.join("fixture")).unwrap();
            let body = "# Synthetic local skill\nCount the supplied lines.\n";
            std::fs::write(root.join("fixture/SKILL.md"), body).unwrap();
            Self {
                root,
                registration: InstalledRegistration {
                    id: "synthetic-line-count".into(),
                    version: "1.0.0".into(),
                    directory: "fixture".into(),
                    source: "fixture:installed-contract-only".into(),
                    owner: 0,
                    sha256: crate::benchmark_store::sha(body.as_bytes()),
                },
                runner: LocalSkillRunner {
                    id: "fixture-count-lines".into(),
                    version: "1".into(),
                    implementation_sha256: "a".repeat(64),
                },
            }
        }
        fn inventory(&self) -> Vec<InstalledSkill> {
            skill_metadata::discover_installed(&self.root, std::slice::from_ref(&self.registration))
                .unwrap()
        }
        fn selection(&self, revision: u64) -> InstalledSelection {
            let inventory = self.inventory();
            select_installed(
                &inventory,
                inventory[0].identity(),
                0,
                &self.runner,
                &[InstalledSupport {
                    skill: inventory[0].identity().clone(),
                    runner: self.runner.clone(),
                }],
                revision,
                0,
            )
            .unwrap()
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
    fn approved(session: &Session, selection: &InstalledSelection) -> Invocation {
        let mut run = session.preview(selection, "one\ntwo", 100, 400).unwrap();
        let exact = run.request().clone();
        run.approve(session, Some(selection), &exact, "user-review-1", 101)
            .unwrap();
        run
    }

    #[test]
    fn discovery_reads_exact_registered_bytes_without_execution_or_installation() {
        let f = Fixture::new();
        let inventory = f.inventory();
        assert_eq!(inventory.len(), 1);
        assert_eq!(inventory[0].identity().version, "1.0.0");
        assert_eq!(inventory[0].identity().source, f.registration.source);
        assert_eq!(inventory[0].identity().sha256, f.registration.sha256);
        assert_eq!(
            inventory[0].instructions(),
            "# Synthetic local skill\nCount the supplied lines.\n"
        );
        assert_eq!(
            inventory[0].identity().path,
            f.root.join("fixture/SKILL.md").to_str().unwrap()
        );
        let mut r = f.registration.clone();
        r.sha256 = "b".repeat(64);
        assert!(skill_metadata::discover_installed(&f.root, &[r]).is_err());
        assert!(
            skill_metadata::discover_installed(
                &f.root,
                &[f.registration.clone(), f.registration.clone()]
            )
            .is_err()
        );
        assert!(
            skill_metadata::discover_installed(&f.root, &vec![f.registration.clone(); 129])
                .is_err()
        );
        assert!(skill_metadata::discover_installed(&f.root.join("missing"), &[]).is_err());
        assert!(!f.root.join("missing").exists());
    }

    #[test]
    fn discovery_denies_traversal_symlinks_special_files_and_byte_overflow() {
        use std::os::unix::fs::symlink;
        let f = Fixture::new();
        for directory in ["..", ".", "fixture/../fixture", "fixture/", ""] {
            let mut r = f.registration.clone();
            r.directory = directory.into();
            assert!(skill_metadata::discover_installed(&f.root, &[r]).is_err());
        }
        let path = f.root.join("fixture/SKILL.md");
        std::fs::remove_file(&path).unwrap();
        symlink("/dev/null", &path).unwrap();
        assert!(
            skill_metadata::discover_installed(&f.root, std::slice::from_ref(&f.registration))
                .is_err()
        );
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(
            skill_metadata::discover_installed(&f.root, std::slice::from_ref(&f.registration))
                .is_err()
        );
        std::fs::remove_dir(&path).unwrap();
        std::fs::write(
            &path,
            vec![b'x'; skill_metadata::MAX_INSTALLED_SKILL_BYTES + 1],
        )
        .unwrap();
        assert!(
            skill_metadata::discover_installed(&f.root, std::slice::from_ref(&f.registration))
                .is_err()
        );
        let alias = f.root.join("alias");
        symlink(f.root.join("fixture"), &alias).unwrap();
        let mut r = f.registration.clone();
        r.directory = "alias".into();
        assert!(skill_metadata::discover_installed(&f.root, &[r]).is_err());
        assert!(skill_metadata::discover_installed(&f.root.join("alias"), &[]).is_err());
    }

    #[test]
    fn discovery_enforces_aggregate_budget_and_valid_utf8_text() {
        let f = Fixture::new();
        let body = vec![b'x'; skill_metadata::MAX_INSTALLED_SKILL_BYTES];
        let mut registrations = Vec::new();
        for n in 0..17 {
            let mut r = f.registration.clone();
            r.id = format!("bounded-{n}");
            r.directory = r.id.clone();
            r.sha256 = crate::benchmark_store::sha(&body);
            std::fs::create_dir(f.root.join(&r.directory)).unwrap();
            std::fs::write(f.root.join(&r.directory).join("SKILL.md"), &body).unwrap();
            registrations.push(r);
        }
        assert_eq!(
            skill_metadata::discover_installed(&f.root, &registrations[..16])
                .unwrap()
                .len(),
            16
        );
        assert!(skill_metadata::discover_installed(&f.root, &registrations).is_err());
        for bytes in [vec![], vec![0xff], vec![0], b" \n".to_vec()] {
            let mut r = f.registration.clone();
            r.sha256 = crate::benchmark_store::sha(&bytes);
            std::fs::write(f.root.join("fixture/SKILL.md"), &bytes).unwrap();
            assert!(skill_metadata::discover_installed(&f.root, &[r]).is_err());
        }
    }

    #[test]
    fn selection_requires_supported_runner_exact_provenance_and_owner() {
        let f = Fixture::new();
        let inventory = f.inventory();
        let exact = inventory[0].identity();
        let choose = |id: &crate::skill_metadata::InstalledIdentity,
                      owner,
                      runner: &LocalSkillRunner,
                      supported: &[InstalledSupport]| {
            select_installed(&inventory, id, owner, runner, supported, 1, 0)
        };
        assert!(choose(exact, 0, &f.runner, &[]).is_err());
        assert!(
            choose(
                exact,
                1,
                &f.runner,
                &[InstalledSupport {
                    skill: exact.clone(),
                    runner: f.runner.clone()
                }]
            )
            .is_err()
        );
        for field in 0..6 {
            let mut wrong = exact.clone();
            match field {
                0 => wrong.id.push('x'),
                1 => wrong.version.push('x'),
                2 => wrong.path.push('x'),
                3 => wrong.source.push('x'),
                4 => wrong.sha256 = "f".repeat(64),
                _ => wrong.owner = 1,
            }
            assert!(
                choose(
                    &wrong,
                    0,
                    &f.runner,
                    &[InstalledSupport {
                        skill: exact.clone(),
                        runner: f.runner.clone()
                    }]
                )
                .is_err()
            );
        }
        assert!(
            select_installed(
                &inventory,
                exact,
                0,
                &f.runner,
                &[InstalledSupport {
                    skill: exact.clone(),
                    runner: f.runner.clone()
                }],
                0,
                0
            )
            .is_err()
        );
    }

    #[test]
    fn exact_review_claim_output_and_receipt_are_one_use() {
        let f = Fixture::new();
        let session = Session::new().unwrap();
        let selection = f.selection(1);
        let mut run = session.preview(&selection, "one\ntwo", 100, 400).unwrap();
        let fresh = f.inventory().remove(0);
        assert!(run.claim(&session, Some(&selection), &fresh, 100).is_err());
        let mut wrong = run.request().clone();
        wrong.input.push('x');
        assert!(
            run.approve(&session, Some(&selection), &wrong, "user-review", 101)
                .is_err()
        );
        let exact = run.request().clone();
        run.approve(&session, Some(&selection), &exact, "user-review", 102)
            .unwrap();
        assert!(
            run.approve(&session, Some(&selection), &exact, "user-review", 102)
                .is_err()
        );
        let claim = run.claim(&session, Some(&selection), &fresh, 103).unwrap();
        assert!(run.claim(&session, Some(&selection), &fresh, 103).is_err());
        assert_eq!(claim.instructions(), fresh.instructions());
        // Synthetic typed runner stand-in only. Does NOT prove installed skill execution.
        let output = claim.request().input.lines().count().to_string();
        run.record_output(&session, Some(&selection), &claim, &output, 104)
            .unwrap();
        assert!(
            run.record_output(&session, Some(&selection), &claim, &output, 104)
                .is_err()
        );
        let review = run.output_review().unwrap().clone();
        let mut changed = review.clone();
        changed.text = "3".into();
        assert!(
            run.accept_output(&session, Some(&selection), &changed, "output-review", 105)
                .is_err()
        );
        let receipt = run
            .accept_output(&session, Some(&selection), &review, "output-review", 106)
            .unwrap();
        assert_eq!(receipt.output.text, "2");
        assert_eq!(receipt.output.sha256, crate::benchmark_store::sha(b"2"));
        assert_eq!(receipt.output.request, exact);
        assert_eq!(receipt.output.claim_id, claim.claim_id());
        assert_eq!(receipt.output.invocation_review_id, "user-review");
        if let Some(dir) = std::env::var_os("TARA_EXPORT_FIXTURE_DIR") {
            std::fs::write(
                std::path::PathBuf::from(dir).join("sr055-synthetic-contract-receipt.json"),
                serde_json::to_vec(&receipt).unwrap(),
            )
            .unwrap();
        }

        assert_eq!(run.phase(), Phase::Completed);
        assert!(
            run.accept_output(&session, Some(&selection), &review, "output-review", 106)
                .is_err()
        );
        assert!(
            serde_json::to_string(&receipt)
                .unwrap()
                .contains("implementation_sha256")
        );
    }

    #[test]
    fn revoke_regrant_and_pause_cycles_terminalize_old_review_and_claim() {
        let f = Fixture::new();
        let session = Session::new().unwrap();
        let selection = f.selection(1);
        let fresh = f.inventory().remove(0);
        for claimed in [false, true] {
            let mut run = approved(&session, &selection);
            let claim =
                claimed.then(|| run.claim(&session, Some(&selection), &fresh, 102).unwrap());
            if let Some(claim) = &claim {
                assert!(
                    run.record_output(&session, None, claim, "late", 103)
                        .is_err()
                );
                assert_eq!(run.phase(), Phase::Unknown);
            } else {
                assert!(run.claim(&session, None, &fresh, 103).is_err());
                assert_eq!(run.phase(), Phase::Denied);
            }
            assert!(run.claim(&session, Some(&selection), &fresh, 104).is_err());
        }
        let mut run = approved(&session, &selection);
        assert!(
            run.claim(&session, Some(&f.selection(3)), &fresh, 102)
                .is_err()
        );
        assert_eq!(run.phase(), Phase::Denied);
        let mut paused = selection.clone();
        paused.pause_revision += 2;
        let mut run = approved(&session, &selection);
        assert!(run.claim(&session, Some(&paused), &fresh, 102).is_err());
    }

    #[test]
    fn restart_expiry_clock_rollback_and_changed_file_deny_without_replay() {
        let f = Fixture::new();
        let session = Session::new().unwrap();
        let selection = f.selection(1);
        let fresh = f.inventory().remove(0);
        for now in [100, 400] {
            let mut run = approved(&session, &selection);
            assert!(run.claim(&session, Some(&selection), &fresh, now).is_err());
            assert_eq!(run.phase(), Phase::Denied);
        }
        for claimed in [false, true] {
            let mut run = approved(&session, &selection);
            let claim =
                claimed.then(|| run.claim(&session, Some(&selection), &fresh, 102).unwrap());
            let restarted = Session::new().unwrap();
            if let Some(claim) = claim {
                assert!(
                    run.record_output(&restarted, Some(&selection), &claim, "late", 103)
                        .is_err()
                );
                assert_eq!(run.phase(), Phase::Unknown);
            } else {
                assert!(
                    run.claim(&restarted, Some(&selection), &fresh, 103)
                        .is_err()
                );
                assert_eq!(run.phase(), Phase::Denied);
            }
        }
        let mut run = approved(&session, &selection);
        let mut changed = f.registration.clone();
        changed.version.push('x');
        let changed = skill_metadata::discover_installed(&f.root, &[changed])
            .unwrap()
            .remove(0);
        assert!(
            run.claim(&session, Some(&selection), &changed, 102)
                .is_err()
        );
        assert_eq!(run.phase(), Phase::Denied);
        std::fs::write(f.root.join("fixture/SKILL.md"), "Changed source").unwrap();
        assert!(skill_metadata::discover_installed(&f.root, &[f.registration.clone()]).is_err());
    }

    #[test]
    fn foreign_claim_invalid_output_and_revoked_output_review_never_receipt() {
        let f = Fixture::new();
        let session = Session::new().unwrap();
        let selection = f.selection(1);
        let fresh = f.inventory().remove(0);
        let mut a = approved(&session, &selection);
        let mut b = approved(&session, &selection);
        let ca = a.claim(&session, Some(&selection), &fresh, 102).unwrap();
        let cb = b.claim(&session, Some(&selection), &fresh, 102).unwrap();
        assert!(
            a.record_output(&session, Some(&selection), &cb, "wrong run", 103)
                .is_err()
        );
        assert!(
            a.record_output(
                &session,
                Some(&selection),
                &ca,
                &"x".repeat(MAX_OUTPUT + 1),
                104
            )
            .is_err()
        );
        assert_eq!(a.phase(), Phase::Unknown);
        b.record_output(&session, Some(&selection), &cb, "synthetic", 104)
            .unwrap();
        let review = b.output_review().unwrap().clone();
        assert!(
            b.accept_output(&session, None, &review, "output-review", 105)
                .is_err()
        );
        assert_eq!(b.phase(), Phase::Unknown);
        assert!(b.output_review().is_none());
        assert!(
            b.accept_output(&session, Some(&selection), &review, "output-review", 106)
                .is_err()
        );
        assert!(session.preview(&selection, "x", 100, 401).is_err());
        assert!(session.preview(&selection, "", 100, 400).is_err());
        assert!(
            session
                .preview(&selection, &"x".repeat(MAX_INPUT + 1), 100, 400)
                .is_err()
        );
    }
}
