//! In-memory Job Buddy application lifecycle contract. No I/O or external submission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Queued,
    Detecting,
    MissingProfileInfo,
    AwaitingReview,
    Approved,
    InProgress,
    Submitted,
    Failed,
    OutcomeUnknown,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    VerifiedProfile,
    User,
    AiSuggestion,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub key: String,
    pub required: bool,
    pub answer: Option<String>,
    pub origin: Origin,
    pub confirmed: bool,
}

impl Field {
    pub fn new(key: &str, required: bool) -> Self {
        Self {
            key: key.into(),
            required,
            answer: None,
            origin: Origin::User,
            confirmed: false,
        }
    }
    fn complete(&self) -> bool {
        self.confirmed && self.answer.as_ref().is_some_and(|s| !s.trim().is_empty())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    WrongState,
    InvalidTarget,
    InvalidField,
    DuplicateField,
    MissingAnswer,
    UnconfirmedAnswer,
    StaleReview,
    MissingReceipt,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    revision: u64,
    pub employer: String,
    pub role: String,
    pub destination: String,
    pub resume_version: String,
    pub fields: Vec<Field>,
}

#[derive(Debug)]
pub struct Application {
    status: Status,
    employer: String,
    role: String,
    destination: String,
    resume_version: String,
    fields: Vec<Field>,
    revision: u64,
    approval: Option<Review>,
    receipt: Option<String>,
}

impl Application {
    // The destination is inert here. The future adapter must validate the origin and permissions.
    pub fn new(
        employer: &str,
        role: &str,
        destination: &str,
        resume_version: &str,
    ) -> Result<Self, Error> {
        if [employer, role, destination, resume_version]
            .iter()
            .any(|s| s.trim().is_empty())
        {
            return Err(Error::InvalidTarget);
        }
        Ok(Self {
            status: Status::Queued,
            employer: employer.into(),
            role: role.into(),
            destination: destination.into(),
            resume_version: resume_version.into(),
            fields: Vec::new(),
            revision: 0,
            approval: None,
            receipt: None,
        })
    }
    pub fn status(&self) -> Status {
        self.status
    }
    pub fn receipt(&self) -> Option<&str> {
        self.receipt.as_deref()
    }
    pub fn fields(&self) -> &[Field] {
        &self.fields
    }
    pub fn start_detection(&mut self) -> Result<(), Error> {
        if self.status != Status::Queued {
            return Err(Error::WrongState);
        }
        self.status = Status::Detecting;
        Ok(())
    }
    pub fn detected(&mut self, fields: Vec<Field>) -> Result<(), Error> {
        if self.status != Status::Detecting {
            return Err(Error::WrongState);
        }
        let mut keys = std::collections::HashSet::new();
        for f in &fields {
            if f.key.trim().is_empty() {
                return Err(Error::InvalidField);
            }
            if !keys.insert(f.key.as_str()) {
                return Err(Error::DuplicateField);
            }
            if f.origin == Origin::AiSuggestion && f.confirmed {
                return Err(Error::UnconfirmedAnswer);
            }
        }
        self.fields = fields;
        self.changed();
        Ok(())
    }
    fn editable(&self) -> bool {
        matches!(
            self.status,
            Status::MissingProfileInfo | Status::AwaitingReview | Status::Approved
        )
    }
    fn changed(&mut self) {
        self.revision += 1;
        self.approval = None;
        self.status = if self.fields.iter().any(|f| f.required && !f.complete()) {
            Status::MissingProfileInfo
        } else {
            Status::AwaitingReview
        };
    }
    pub fn set_answer(&mut self, key: &str, answer: &str, origin: Origin) -> Result<(), Error> {
        if !self.editable() {
            return Err(Error::WrongState);
        }
        let f = self
            .fields
            .iter_mut()
            .find(|f| f.key == key)
            .ok_or(Error::InvalidField)?;
        f.answer = (!answer.trim().is_empty()).then(|| answer.to_owned());
        f.origin = origin;
        // Even a sourced answer must be reviewed before it can be sent.
        f.confirmed = false;
        self.changed();
        Ok(())
    }
    pub fn confirm_answer(&mut self, key: &str) -> Result<(), Error> {
        if !self.editable() {
            return Err(Error::WrongState);
        }
        let f = self
            .fields
            .iter_mut()
            .find(|f| f.key == key)
            .ok_or(Error::InvalidField)?;
        if f.answer.as_ref().is_none_or(|s| s.trim().is_empty()) {
            return Err(Error::MissingAnswer);
        }
        f.confirmed = true;
        self.changed();
        Ok(())
    }
    pub fn review(&self) -> Result<Review, Error> {
        if !self.editable() {
            return Err(Error::WrongState);
        }
        if self.fields.iter().any(|f| f.required && !f.complete()) {
            return Err(Error::MissingAnswer);
        }
        if self
            .fields
            .iter()
            .any(|f| f.answer.is_some() && !f.complete())
        {
            return Err(Error::UnconfirmedAnswer);
        }
        Ok(Review {
            revision: self.revision,
            employer: self.employer.clone(),
            role: self.role.clone(),
            destination: self.destination.clone(),
            resume_version: self.resume_version.clone(),
            fields: self.fields.clone(),
        })
    }
    pub fn approve(&mut self, review: &Review) -> Result<(), Error> {
        if &self.review()? != review {
            return Err(Error::StaleReview);
        }
        self.approval = Some(review.clone());
        self.status = Status::Approved;
        Ok(())
    }
    pub fn begin_submission(&mut self, review: &Review) -> Result<Review, Error> {
        if self.status != Status::Approved {
            return Err(Error::WrongState);
        }
        if self.approval.as_ref() != Some(review) {
            return Err(Error::StaleReview);
        }
        let payload = self.approval.take().ok_or(Error::StaleReview)?;
        self.status = Status::InProgress;
        Ok(payload)
    }
    pub fn submitted(&mut self, receipt: &str) -> Result<(), Error> {
        if !matches!(self.status, Status::InProgress | Status::OutcomeUnknown) {
            return Err(Error::WrongState);
        }
        if receipt.trim().is_empty() {
            return Err(Error::MissingReceipt);
        }
        // The adapter must supply authoritative receipt evidence, not a model guess.
        self.receipt = Some(receipt.into());
        self.status = Status::Submitted;
        Ok(())
    }
    pub fn failed(&mut self, definitely_not_submitted: bool) -> Result<(), Error> {
        if !matches!(self.status, Status::Detecting | Status::InProgress) {
            return Err(Error::WrongState);
        }
        self.status = if self.status == Status::Detecting || definitely_not_submitted {
            Status::Failed
        } else {
            Status::OutcomeUnknown
        };
        Ok(())
    }
    pub fn retry(&mut self) -> Result<(), Error> {
        if self.status != Status::Failed {
            return Err(Error::WrongState);
        }
        self.approval = None;
        self.fields.clear();
        self.revision += 1;
        self.status = Status::Queued;
        Ok(())
    }
    pub fn cancel(&mut self) -> Result<(), Error> {
        if !matches!(
            self.status,
            Status::Queued
                | Status::Detecting
                | Status::MissingProfileInfo
                | Status::AwaitingReview
                | Status::Approved
                | Status::Failed
        ) {
            return Err(Error::WrongState);
        }
        self.approval = None;
        self.status = Status::Cancelled;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app() -> Application {
        let mut a = Application::new(
            "Example",
            "Engineer",
            "https://example.invalid/jobs/1",
            "resume-v1",
        )
        .unwrap();
        a.start_detection().unwrap();
        a.detected(vec![
            Field::new("experience", true),
            Field::new("optional", false),
        ])
        .unwrap();
        a
    }
    fn ready() -> Application {
        let mut a = app();
        a.set_answer("experience", "3 years", Origin::VerifiedProfile)
            .unwrap();
        a.confirm_answer("experience").unwrap();
        a
    }
    #[test]
    fn required_and_ai_answers_must_be_confirmed() {
        let mut a = app();
        assert_eq!(a.status(), Status::MissingProfileInfo);
        assert_eq!(a.review(), Err(Error::MissingAnswer));
        a.set_answer("experience", "Draft answer", Origin::AiSuggestion)
            .unwrap();
        assert_eq!(a.review(), Err(Error::MissingAnswer));
        a.confirm_answer("experience").unwrap();
        a.set_answer("optional", "Optional draft", Origin::AiSuggestion)
            .unwrap();
        assert_eq!(a.review(), Err(Error::UnconfirmedAnswer));
        a.confirm_answer("optional").unwrap();
        assert!(a.review().is_ok());
    }
    #[test]
    fn approval_is_bound_to_exact_payload_and_consumed_once() {
        let mut a = ready();
        let old = a.review().unwrap();
        a.approve(&old).unwrap();
        a.set_answer("experience", "4 years", Origin::User).unwrap();
        a.confirm_answer("experience").unwrap();
        assert_eq!(a.approve(&old), Err(Error::StaleReview));
        assert_eq!(a.begin_submission(&old), Err(Error::WrongState));
        let current = a.review().unwrap();
        a.approve(&current).unwrap();
        let mut modified = current.clone();
        modified.destination = "https://other.invalid".into();
        assert_eq!(a.begin_submission(&modified), Err(Error::StaleReview));
        assert_eq!(a.begin_submission(&current).unwrap(), current);
        assert_eq!(a.begin_submission(&current), Err(Error::WrongState));
        assert_eq!(a.submitted(""), Err(Error::MissingReceipt));
        a.submitted("fixture-confirmation").unwrap();
        assert_eq!(a.status(), Status::Submitted);
        assert_eq!(a.receipt(), Some("fixture-confirmation"));
    }
    #[test]
    fn ambiguous_submission_cannot_be_retried_or_cancelled() {
        let mut a = ready();
        let r = a.review().unwrap();
        a.approve(&r).unwrap();
        a.begin_submission(&r).unwrap();
        a.failed(false).unwrap();
        assert_eq!(a.status(), Status::OutcomeUnknown);
        assert_eq!(a.retry(), Err(Error::WrongState));
        assert_eq!(a.cancel(), Err(Error::WrongState));
        a.submitted("reconciled-fixture").unwrap();
    }
    #[test]
    fn known_failure_restarts_detection_and_requires_fresh_review() {
        let mut a = ready();
        let r = a.review().unwrap();
        a.approve(&r).unwrap();
        a.begin_submission(&r).unwrap();
        a.failed(true).unwrap();
        a.retry().unwrap();
        assert_eq!(a.status(), Status::Queued);
        assert_eq!(a.begin_submission(&r), Err(Error::WrongState));
        a.start_detection().unwrap();
        a.detected(vec![Field::new("experience", true)]).unwrap();
        assert_eq!(a.status(), Status::MissingProfileInfo);
        a.cancel().unwrap();
        assert_eq!(a.status(), Status::Cancelled);
    }
    #[test]
    fn malformed_fields_and_unreviewed_submit_rejected() {
        assert!(matches!(
            Application::new("Company", "Role", "", "v1"),
            Err(Error::InvalidTarget)
        ));
        let mut a = Application::new("Company", "Role", "https://example.invalid", "v1").unwrap();
        assert_eq!(a.review(), Err(Error::WrongState));
        a.start_detection().unwrap();
        assert_eq!(
            a.detected(vec![Field::new("a", true), Field::new("a", false)]),
            Err(Error::DuplicateField)
        );
        assert_eq!(
            a.detected(vec![Field::new("", true)]),
            Err(Error::InvalidField)
        );
        assert_eq!(a.status(), Status::Detecting);
        a.failed(false).unwrap();
        assert_eq!(a.status(), Status::Failed);
    }
    #[test]
    fn lifecycle_transition_matrix_rejects_disallowed_actions() {
        use Status::*;
        let states = [
            Queued,
            Detecting,
            MissingProfileInfo,
            AwaitingReview,
            Approved,
            InProgress,
            Submitted,
            Failed,
            OutcomeUnknown,
            Cancelled,
        ];
        // Construct each reachable state independently before each action.
        fn fixture(target: Status) -> Application {
            if matches!(target, Queued | Detecting) {
                let mut a = Application::new(
                    "Example",
                    "Engineer",
                    "https://example.invalid/jobs/1",
                    "resume-v1",
                )
                .unwrap();
                if target == Detecting {
                    a.start_detection().unwrap();
                }
                return a;
            }
            if target == MissingProfileInfo {
                return app();
            }
            let mut a = ready();
            if target == AwaitingReview {
                return a;
            }
            if target == Cancelled {
                a.cancel().unwrap();
                return a;
            }
            let review = a.review().unwrap();
            a.approve(&review).unwrap();
            if target == Approved {
                return a;
            }
            a.begin_submission(&review).unwrap();
            match target {
                InProgress => (),
                Submitted => a.submitted("fixture-receipt").unwrap(),
                Failed => a.failed(true).unwrap(),
                OutcomeUnknown => a.failed(false).unwrap(),
                _ => unreachable!(),
            }
            a
        }
        // Independent expected transition table for the seven lifecycle actions.
        for state in states {
            for action in 0..7 {
                let mut a = fixture(state);
                assert_eq!(a.status(), state);
                let expected = match (state, action) {
                    (Queued, 0) => Some(Detecting),
                    (Approved, 1) => Some(InProgress),
                    (InProgress | OutcomeUnknown, 2) => Some(Submitted),
                    (Detecting | InProgress, 3) => Some(Failed),
                    (Detecting, 4) => Some(Failed),
                    (InProgress, 4) => Some(OutcomeUnknown),
                    (Failed, 5) => Some(Queued),
                    (
                        Queued | Detecting | MissingProfileInfo | AwaitingReview | Approved
                        | Failed,
                        6,
                    ) => Some(Cancelled),
                    _ => None,
                };
                let result = match action {
                    0 => a.start_detection(),
                    1 => {
                        let review = a
                            .approval
                            .clone()
                            .unwrap_or_else(|| ready().review().unwrap());
                        a.begin_submission(&review).map(|_| ())
                    }
                    2 => a.submitted("fixture-receipt"),
                    3 => a.failed(true),
                    4 => a.failed(false),
                    5 => a.retry(),
                    6 => a.cancel(),
                    _ => unreachable!(),
                };
                match expected {
                    Some(status) => {
                        assert!(result.is_ok(), "{state:?} action {action}");
                        assert_eq!(a.status(), status);
                    }
                    None => {
                        assert_eq!(result, Err(Error::WrongState), "{state:?} action {action}");
                        assert_eq!(a.status(), state);
                    }
                }
                if a.status() == Submitted {
                    assert!(a.receipt().is_some());
                }
                if a.status() != Approved {
                    assert!(a.approval.is_none());
                }
            }
        }
    }
}
