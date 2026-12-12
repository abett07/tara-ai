//! Controlled, bounded paired evidence. No provider calls, registry writes, or promotion.
use ring::digest::{SHA256, digest};
use std::collections::{BTreeMap, BTreeSet};

fn hash(fields: &[&str]) -> String {
    let mut bytes = Vec::new();
    for field in fields {
        bytes.extend_from_slice(&(field.len() as u64).to_be_bytes());
        bytes.extend_from_slice(field.as_bytes());
    }
    digest(&SHA256, &bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn text(value: &str, limit: usize) -> bool {
    !value.trim().is_empty() && value.len() <= limit && !value.contains('\0')
}
fn sha(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub label: String,
    pub input: String,
    pub source: String,
}
impl Case {
    pub fn id(&self) -> String {
        hash(&[
            "tara-benchmark-case-v1",
            &self.label,
            &self.source,
            &self.input,
        ])
    }
    pub fn input_hash(&self) -> String {
        hash(&["tara-benchmark-input-v1", &self.source, &self.input])
    }
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Skill {
    pub id: i64,
    pub revision: i64,
    pub body_hash: String,
}
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum Arm {
    Baseline,
    Skill,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Outcome {
    Pending,
    Missing,
    Failed,
    Unknown,
    Completed {
        output_hash: String,
        evidence: String,
    },
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Run {
    pub id: i64,
    pub executor: String,
    pub case_id: String,
    pub input_hash: String,
    /// Exact reviewed provider/model/parameters snapshot digest, same in both arms.
    pub config_hash: String,
    pub arm: Arm,
    pub skill: Option<Skill>,
    pub outcome: Outcome,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Review {
    pub run_id: i64,
    pub output_hash: String,
    pub rubric_hash: String,
    pub reviewer: String,
    pub evidence: String,
    /// Integer basis points, 0..=10000. Assigned by an independent reviewer only.
    pub score: u16,
}
pub struct Benchmark {
    cases: BTreeMap<String, Case>,
    skill: Skill,
    config_hash: String,
    rubric_hash: String,
    runs: BTreeMap<(String, Arm), Run>,
    reviews: BTreeMap<i64, Review>,
}
#[derive(Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Summary {
    pub paired: usize,
    pub wins: usize,
    pub ties: usize,
    pub losses: usize,
    pub missing_pairs: usize,
    pub unreviewed_pairs: usize,
    /// Exact numerator for a mean in score basis points. Denominator is paired.
    pub total_difference: i64,
    /// Per-case deterministic exact output equality, not an evaluation score.
    pub identical_outputs: Vec<String>,
}
impl Benchmark {
    pub fn new(
        cases: Vec<Case>,
        skill: Skill,
        config_hash: String,
        rubric_hash: String,
    ) -> Result<Self, &'static str> {
        if cases.is_empty()
            || cases.len() > 50
            || skill.id <= 0
            || skill.revision <= 0
            || !sha(&skill.body_hash)
            || !sha(&config_hash)
            || !sha(&rubric_hash)
        {
            return Err("invalid benchmark bounds or provenance");
        }
        let mut map = BTreeMap::new();
        let mut labels = BTreeSet::new();
        let mut total = 0;
        for case in cases {
            total += case.input.len();
            if !text(&case.label, 128)
                || !text(&case.input, 32768)
                || !text(&case.source, 512)
                || !labels.insert(case.label.clone())
                || map.insert(case.id(), case).is_some()
                || total > 1024 * 1024
            {
                return Err("invalid or repeated case");
            }
        }
        Ok(Self {
            cases: map,
            skill,
            config_hash,
            rubric_hash,
            runs: BTreeMap::new(),
            reviews: BTreeMap::new(),
        })
    }
    pub fn case_ids(&self) -> Vec<String> {
        self.cases.keys().cloned().collect()
    }
    /// Content-addressed manifest identity, independent of caller case ordering.
    pub fn manifest_hash(&self) -> String {
        let ids = self.case_ids().join("");
        hash(&[
            "tara-benchmark-v1",
            &ids,
            &self.skill.id.to_string(),
            &self.skill.revision.to_string(),
            &self.skill.body_hash,
            &self.config_hash,
            &self.rubric_hash,
        ])
    }
    pub fn attach(&mut self, run: Run) -> Result<(), &'static str> {
        let case = self.cases.get(&run.case_id).ok_or("unknown case")?;
        if run.id <= 0
            || !text(&run.executor, 128)
            || run.input_hash != case.input_hash()
            || run.config_hash != self.config_hash
            || match run.arm {
                Arm::Baseline => run.skill.is_some(),
                Arm::Skill => run.skill.as_ref() != Some(&self.skill),
            }
        {
            return Err("run does not match the reviewed pair");
        }
        if let Outcome::Completed {
            output_hash,
            evidence,
        } = &run.outcome
        {
            if !sha(output_hash) || !text(evidence, 512) {
                return Err("invalid completed evidence");
            }
        }
        let key = (run.case_id.clone(), run.arm);
        if let Some(existing) = self.runs.get(&key) {
            if existing == &run {
                return Ok(());
            }
            return Err("arm already bound; create a new benchmark for a rerun");
        }
        if self.runs.values().any(|old| old.id == run.id) {
            return Err("run already used");
        }
        self.runs.insert(key, run);
        Ok(())
    }
    /// Pending runs may transition once, preserving their approved input and executor lineage.
    pub fn complete(&mut self, id: i64, outcome: Outcome) -> Result<(), &'static str> {
        let run = self
            .runs
            .values_mut()
            .find(|run| run.id == id)
            .ok_or("unknown run")?;
        if !matches!(run.outcome, Outcome::Pending) || matches!(outcome, Outcome::Pending) {
            return Err("terminal outcomes are immutable");
        }
        if let Outcome::Completed {
            output_hash,
            evidence,
        } = &outcome
        {
            if !sha(output_hash) || !text(evidence, 512) {
                return Err("invalid completed evidence");
            }
        }
        run.outcome = outcome;
        Ok(())
    }
    /// Caller must authenticate reviewer identity and resolve evidence through the run store.
    /// Self-review across either arm is rejected, including reviews entered before the other arm.
    pub fn review(&mut self, review: Review) -> Result<(), &'static str> {
        let run = self
            .runs
            .values()
            .find(|run| run.id == review.run_id)
            .ok_or("unknown run")?;
        let Outcome::Completed { output_hash, .. } = &run.outcome else {
            return Err("run has no complete outcome");
        };
        if review.score > 10000
            || review.rubric_hash != self.rubric_hash
            || review.output_hash != *output_hash
            || !text(&review.reviewer, 128)
            || !text(&review.evidence, 512)
            || self
                .runs
                .values()
                .any(|r| r.case_id == run.case_id && r.executor == review.reviewer)
        {
            return Err("review is not independent or evidence-bound");
        }
        if let Some(old) = self.reviews.get(&review.run_id) {
            return if old == &review {
                Ok(())
            } else {
                Err("review already bound")
            };
        }
        self.reviews.insert(review.run_id, review);
        Ok(())
    }
    pub fn explicit_pairs(&self) -> Result<Vec<(String, u16, u16)>, &'static str> {
        let mut out = Vec::new();
        for case in self.cases.keys() {
            let a = self
                .runs
                .get(&(case.clone(), Arm::Baseline))
                .ok_or("missing baseline")?;
            let b = self
                .runs
                .get(&(case.clone(), Arm::Skill))
                .ok_or("missing assisted")?;
            let a = self.reviews.get(&a.id).ok_or("unreviewed baseline")?;
            let b = self.reviews.get(&b.id).ok_or("unreviewed assisted")?;
            out.push((case.clone(), a.score, b.score));
        }
        Ok(out)
    }
    pub fn summarize(&self) -> Summary {
        let mut summary = Summary::default();
        for case_id in self.cases.keys() {
            let pair = (
                self.runs.get(&(case_id.clone(), Arm::Baseline)),
                self.runs.get(&(case_id.clone(), Arm::Skill)),
            );
            let (Some(baseline), Some(skill)) = pair else {
                summary.missing_pairs += 1;
                continue;
            };
            let (
                Outcome::Completed { output_hash: a, .. },
                Outcome::Completed { output_hash: b, .. },
            ) = (&baseline.outcome, &skill.outcome)
            else {
                summary.missing_pairs += 1;
                continue;
            };
            if a == b {
                summary.identical_outputs.push(case_id.clone());
            }
            let (Some(a), Some(b)) = (self.reviews.get(&baseline.id), self.reviews.get(&skill.id))
            else {
                summary.unreviewed_pairs += 1;
                continue;
            };
            // Recheck both executors to invalidate a reviewer who later became a paired author.
            if [&baseline.executor, &skill.executor].contains(&&a.reviewer)
                || [&baseline.executor, &skill.executor].contains(&&b.reviewer)
            {
                summary.unreviewed_pairs += 1;
                continue;
            }
            let difference = i64::from(b.score) - i64::from(a.score);
            summary.total_difference += difference;
            summary.paired += 1;
            match difference.cmp(&0) {
                std::cmp::Ordering::Greater => summary.wins += 1,
                std::cmp::Ordering::Equal => summary.ties += 1,
                std::cmp::Ordering::Less => summary.losses += 1,
            }
        }
        summary
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn case(label: &str) -> Case {
        Case {
            label: label.into(),
            input: "Exact synthetic input\n".into(),
            source: "fixture:synthetic-v1".into(),
        }
    }
    fn skill() -> Skill {
        Skill {
            id: 1,
            revision: 2,
            body_hash: "a".repeat(64),
        }
    }
    fn benchmark(cases: Vec<Case>) -> Benchmark {
        Benchmark::new(cases, skill(), "b".repeat(64), "c".repeat(64)).unwrap()
    }
    fn run(id: i64, arm: Arm, c: &Case, outcome: Outcome) -> Run {
        Run {
            id,
            executor: format!("executor-{id}"),
            case_id: c.id(),
            input_hash: c.input_hash(),
            config_hash: "b".repeat(64),
            arm,
            skill: (arm == Arm::Skill).then(skill),
            outcome,
        }
    }
    fn completed() -> Outcome {
        Outcome::Completed {
            output_hash: "d".repeat(64),
            evidence: "run-store:synthetic-output".into(),
        }
    }
    fn review(id: i64, score: u16) -> Review {
        Review {
            run_id: id,
            score,
            reviewer: "independent-human".into(),
            output_hash: "d".repeat(64),
            rubric_hash: "c".repeat(64),
            evidence: "review:synthetic".into(),
        }
    }
    #[test]
    fn stable_ids_provenance_and_pair_fencing() {
        let c = case("one");
        let d = case("two");
        let mut a = benchmark(vec![c.clone(), d.clone()]);
        let b = benchmark(vec![d, c.clone()]);
        assert_eq!(a.manifest_hash(), b.manifest_hash());
        let mut changed = c.clone();
        changed.input.push(' ');
        assert_ne!(c.id(), changed.id());
        let first = run(1, Arm::Baseline, &c, completed());
        a.attach(first.clone()).unwrap();
        a.attach(first).unwrap();
        let mut wrong = run(2, Arm::Skill, &c, completed());
        wrong.input_hash = "e".repeat(64);
        assert!(a.attach(wrong).is_err());
        assert!(a.attach(run(1, Arm::Skill, &c, completed())).is_err());
        a.attach(run(2, Arm::Skill, &c, completed())).unwrap();
        assert_eq!(a.summarize().unreviewed_pairs, 1);
        let mut self_review = review(1, 5000);
        self_review.reviewer = "executor-2".into();
        assert!(a.review(self_review).is_err());
        a.review(review(1, 5000)).unwrap();
        a.review(review(2, 6000)).unwrap();
        assert_eq!(
            a.summarize(),
            Summary {
                paired: 1,
                wins: 1,
                total_difference: 1000,
                missing_pairs: 1,
                identical_outputs: vec![c.id()],
                ..Summary::default()
            }
        );
    }
    #[test]
    fn pending_missing_failed_and_review_immutability_are_preserved() {
        let c = case("one");
        let mut a = benchmark(vec![c.clone()]);
        a.attach(run(1, Arm::Baseline, &c, Outcome::Pending))
            .unwrap();
        a.complete(1, Outcome::Missing).unwrap();
        a.attach(run(2, Arm::Skill, &c, Outcome::Failed)).unwrap();
        assert_eq!(a.summarize().missing_pairs, 1);
        let mut b = benchmark(vec![c.clone()]);
        b.attach(run(1, Arm::Baseline, &c, completed())).unwrap();
        b.attach(run(2, Arm::Skill, &c, completed())).unwrap();
        b.review(review(1, 5000)).unwrap();
        assert!(b.review(review(1, 5001)).is_err());
        let mut wrong = review(2, 7000);
        wrong.rubric_hash = "f".repeat(64);
        assert!(b.review(wrong).is_err());
        let mut wrong = review(2, 7000);
        wrong.output_hash = "f".repeat(64);
        assert!(b.review(wrong).is_err());
        b.review(review(2, 5000)).unwrap();
        assert_eq!(b.summarize().ties, 1);
    }

    #[test]
    fn missing_unknown_and_unreviewed_are_never_zero_scores() {
        let c = case("one");
        let mut a = benchmark(vec![c.clone()]);
        a.attach(run(1, Arm::Baseline, &c, Outcome::Pending))
            .unwrap();
        a.attach(run(2, Arm::Skill, &c, Outcome::Pending)).unwrap();
        a.complete(1, completed()).unwrap();
        a.complete(2, Outcome::Unknown).unwrap();
        assert!(a.complete(2, completed()).is_err());
        assert!(a.review(review(2, 9000)).is_err());
        assert_eq!(a.summarize().missing_pairs, 1);
        assert_eq!(a.summarize().paired, 0);
        assert!(
            Benchmark::new(vec![c.clone(), c], skill(), "b".repeat(64), "c".repeat(64)).is_err()
        );
    }
}
