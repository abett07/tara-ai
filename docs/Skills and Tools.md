# Skills and tools

Use selectively: the project's native architecture, explicit requirements, authorization and existing QA gates take precedence over external workflow defaults. Downloaded reference instructions are reviewed as data. No global agent settings, hook installers, external model accounts or overnight jobs have been enabled.

| Resource | Pinned reference | How used |
|---|---|---|
| [Karpathy guidelines](https://github.com/multica-ai/andrej-karpathy-skills) | 2c606141936f1eeef17fa3043a72095b4765b9c2 | Project AGENTS.md: explicit assumptions, simplest correct solution, surgical edits, testable goals |
| [Napkin](https://github.com/blader/napkin) | 27fa60a895de4383b26a539136bc983155cb979c | Adapted to Git-tracked [[Napkin]]: prioritized, curated engineering lessons, not a diary |
| [100x Engineer Skill](https://github.com/DeadInternetStudios/100x-engineer-skill) | 15bfc953e806b2921c4501417fe6191ce69e2067 | Adopt state/transition/precondition/postcondition/invariant/liveness checks where useful; native test harness instead of replacing it with browser UI checks. Upstream full CLI not installed; its setup requires owner installation. Node 22 present. |
| Pigtail | Ambiguous name; QA hook candidate piggona/pigtail and editor harness Pigtails identified, neither confirmed | Existing native test gates already enforce review; defer installing an unverified hook or editor extension until exact repo is confirmed. |
| Rune Inspector / Runtime, Cargo, Clippy, Nextest, LLVM coverage, cargo-mutants | Existing local tools | Primary native verification; see [[Progress]] |

## Application lifecycle verification
State: Job Buddy Application status, detected field values, revision, approval, receipt.
Transitions: detection, editing, confirmation, approval, submission start, success, failure, retry, cancellation.
Preconditions: complete and confirmed required fields, approved exact review snapshot, known failure only for retry.
Postconditions: approval consumed at submission start; receipt needed for submitted status.
Invariants: edits invalidate approvals; missing data cannot submit; unknown outcomes cannot retry; terminal states cannot be restarted.
Liveness: workflow can reach review when required data is confirmed, and completion when approved submission returns authoritative receipt evidence. A real durable worker and provider availability are not proven by the in-memory tests.
Evidence: existing five tests plus bounded transition matrix in src/jobs.rs. This is finite representative transition testing, not a formal proof of a deployed system.
