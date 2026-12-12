//! Scope-limited domain starter plans. No external service or submission is implied.
pub struct Starter {
    pub name: &'static str,
    pub detail: &'static str,
    pub steps: &'static str,
}
pub const STARTERS: [Starter; 7] = [
    Starter {
        name: "Job Buddy",
        detail: "Application preparation from approved facts; no ATS submission.",
        steps: "checklist: Confirm target role and employer; Review resume evidence; Identify unanswered fields; Verify application destination | reason: Prepare an application review from the approved goal and scoped facts. Separate verified facts, missing information, and suggested answers. Do not invent credentials or submit anything. | note: Review and explicitly authorize any eventual external application separately.",
    },
    Starter {
        name: "Scout",
        detail: "Lead qualification and outreach draft; no discovery or send.",
        steps: "checklist: Import source records; Verify company and contact evidence; Deduplicate candidates; Check outreach permission | reason: From the approved goal and supplied facts, draft a lead qualification table with source status, unknowns and a tailored outreach draft. Do not invent contacts or send messages. | note: Verify each lead and review outreach before any external send.",
    },
    Starter {
        name: "Groovy",
        detail: "Routine design and guarded execution checklist.",
        steps: "reason: Propose a bounded routine for the approved goal, including frequency, exact actions, permissions, failure and stop conditions. Do not claim a schedule already exists. | checklist: Review proposed steps; Choose /schedule or /every interval; Confirm scope; Approve each due proposal",
    },
    Starter {
        name: "Orbit",
        detail: "Structured interface and tool workflow specification.",
        steps: "reason: Design a validated native UI data schema and a typed tool workflow for the approved goal. Separate read and write actions, required approvals and failure states. Treat generated content as data. | checklist: Validate schema; Review permissions; Test empty and malformed data; Verify native rendering",
    },
    Starter {
        name: "Xboard",
        detail: "Metric definitions and review brief from supplied data.",
        steps: "checklist: Identify approved data sources; Specify units and time range; Check missing records; Define refresh and review cadence | reason: Draft a metric review using only approved supplied data, distinguishing unavailable values from zero. Include definitions and next questions. Do not claim live dashboard data. | note: Review metrics and configure a real source before refresh automation.",
    },
    Starter {
        name: "Crusoe",
        detail: "Evaluation and engineering review plan; no training job.",
        steps: "reason: Design a reproducible evaluation for the approved goal, with acceptance tests, negative fixtures, baseline metrics and rollback criteria. Do not claim a model was trained or code executed. | checklist: Review dataset permission; Freeze baseline; Run authorized tests; Record evidence",
    },
    Starter {
        name: "JARVIS",
        detail: "Personal assistant checklist and reminder design; no audio service.",
        steps: "reason: Produce a concise personal action plan from the approved goal and scoped preferences. Identify decisions, reminders, and actions needing consent. | checklist: Confirm dates and time zone; Review proposed reminders; Create explicit schedule; Approve consequential actions",
    },
];
#[cfg(test)]
mod tests {
    #[test]
    fn all_starters_are_valid_bounded_reviewable_plans() {
        for starter in super::STARTERS {
            let steps = crate::plans::parse(starter.steps).unwrap();
            assert!(steps.len() >= 2);
            assert!(steps.iter().all(|s| !s.operation.is_tool()));
        }
    }
}
