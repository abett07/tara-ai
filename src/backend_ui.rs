//! Rune Kit review controls for the shared backend; no web or duplicate app shell.
use crate::{app::State, backend_app::BackendState};
use rune::{El, TextEdit, col, text};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};
fn note(s: impl Into<String>, k: &Kit) -> El {
    text(s.into())
        .font(k.ty.small)
        .color(k.c.text_muted)
        .wrap_anywhere()
}
fn field(
    v: &TextEdit,
    label: &str,
    key: &str,
    edit: fn(&mut State) -> &mut TextEdit,
    k: &Kit,
) -> El {
    col().w_full().gap(4.).child(note(label, k)).child(
        TextInput::new(v)
            .label(label)
            .width(None)
            .on_edit(edit)
            .build(k)
            .key(key),
    )
}
fn action(label: &str, key: &str, f: fn(&mut State), k: &Kit) -> El {
    Button::new(label)
        .variant(ButtonVariant::Outline)
        .on_press(f)
        .build(k)
        .key(key)
}
fn card(title: &str, k: &Kit) -> El {
    col()
        .w_full()
        .gap(8.)
        .padding(12.)
        .radius(12.)
        .fill(k.c.layer_01)
        .child(text(title).font(k.ty.ui_medium).color(k.c.text_base))
}
fn message(b: &BackendState, k: &Kit) -> El {
    note(b.notice.clone().unwrap_or_default(), k)
}
pub fn reviews(s: &State, k: &Kit) -> El {
    let b = &s.backend;
    let mut body = col().w_full().gap(12.).child(action(
        "Refresh backend reviews",
        "backend-refresh",
        State::refresh_backend,
        k,
    ));
    if b.owner != Some(s.active_bot_id()) {
        return body.child(note("Refresh current agent's backend records.", k));
    }
    body = body.child(message(b, k));
    let mut q=card("Unknown worker outcomes",k).child(note("Reconciliation frees capacity only. Confirm the worker stopped and provide evidence. Unknown history remains; replay is never authorized.",k));
    for held in &b.quarantines {
        let held = held.clone();
        let id = held.run;
        q = q.child(
            Button::new(format!("Review stopped worker · run {}", held.run))
                .on_press(move |s: &mut State| s.begin_worker_reconcile(held.clone()))
                .build(k)
                .key(format!("worker-review-{}", id)),
        );
    }
    if let Some(held) = &b.reconcile {
        q = q
            .child(note(
                format!(
                    "Run {} · agent {} · last observation {}",
                    held.run, held.owner, held.last_at
                ),
                k,
            ))
            .child(
                Button::new(if b.stop_confirmed {
                    "Confirmed stopped"
                } else {
                    "Confirm worker stopped"
                })
                .pressed(b.stop_confirmed)
                .on_press(|s: &mut State| s.backend.stop_confirmed = !s.backend.stop_confirmed)
                .build(k)
                .key("worker-stop-confirm"),
            )
            .child(field(
                &b.stop_evidence,
                "Stop evidence reference",
                "worker-stop-evidence",
                |s| &mut s.backend.stop_evidence,
                k,
            ))
            .child(action(
                "Apply exact reconciliation",
                "worker-reconcile",
                State::reconcile_backend_worker,
                k,
            ));
    }
    body = body.child(q);
    let mut tz=card("Named-timezone recurrence",k).child(note("Finite daily/weekly recurrence (every_days), up to 50 reviewed instants within 366 days. Explicit gap Reject/Skip/ShiftForward and fold Reject/Earlier/Later. Task uses note:, checklist: or reason:. Each occurrence requires approval.",k))
 .child(note(r#"JSON: {"zone":"America/Chicago","start":"2027-01-15 09:00","every_days":7,"count":3,"gap":"Reject","fold":"Reject","task":"note: My reviewed task"}"#,k))
 .child(field(&b.timezone_input,"Recurrence JSON","timezone-input",|s|&mut s.backend.timezone_input,k)).child(action("Preview timezone recurrence","timezone-preview",State::preview_timezone,k));
    if let Some(p) = &b.timezone_preview {
        tz = tz.child(note(
            format!(
                "{} · TZif SHA256 {} · skipped gaps {:?}",
                p.spec.zone, p.tzif_hash, p.skipped
            ),
            k,
        ));
        for (due, label) in p.due.iter().zip(&p.labels) {
            tz = tz.child(note(format!("{label} · UTC epoch: {due}"), k));
        }
        tz = tz.child(action(
            "Save exact reviewed recurrence",
            "timezone-save",
            State::save_backend_timezone,
            k,
        ));
    }
    for p in &b.timezones {
        let snap = p.clone();
        let toggle = if p.status == "paused" {
            "active"
        } else {
            "paused"
        };
        tz = tz.child(note(
            format!(
                "Recurrence {} · {} · {} · next due {:?}",
                p.id, p.preview.spec.zone, p.status, p.next_due
            ),
            k,
        ));
        if matches!(p.status.as_str(), "active" | "paused") {
            tz = tz.child(
                Button::new(if toggle == "active" {
                    "Resume recurrence"
                } else {
                    "Pause recurrence"
                })
                .on_press(move |s: &mut State| s.change_backend_timezone(&snap, toggle))
                .build(k)
                .key(format!("timezone-toggle-{}", p.id)),
            );
            let snap = p.clone();
            tz = tz.child(
                Button::new("Cancel recurrence")
                    .on_press(move |s: &mut State| s.change_backend_timezone(&snap, "cancelled"))
                    .build(k)
                    .key(format!("timezone-cancel-{}", p.id)),
            );
        }
    }
    body = body.child(tz);
    let mut ats=card("Synthetic ATS manifest review",k).child(note("Bundled fixture only. Original resume bytes are checked locally. Actual upload and submission remain disabled.",k));
    if let Some(snapshot) = &s
        .store
        .as_ref()
        .and_then(|v| v.job_snapshot(s.active_bot_id()).ok())
    {
        for draft in &snapshot.drafts {
            let draft = draft.clone();
            let id = draft.id;
            ats = ats.child(
                Button::new(format!("Review synthetic fields · draft {}", draft.id))
                    .on_press(move |s: &mut State| s.prepare_backend_ats(draft.clone()))
                    .build(k)
                    .key(format!("ats-draft-{}", id)),
            );
        }
    }
    if let Some(draft) = &b.ats_draft {
        ats = ats.child(note(
            format!(
                "Exact destination {} · candidate {} · resume {}",
                draft.destination, draft.candidate_version, draft.resume_version
            ),
            k,
        ));
        if let Some(c) = s
            .store
            .as_ref()
            .and_then(|v| v.job_snapshot(s.active_bot_id()).ok())
            .and_then(|v| v.candidate)
        {
            ats = ats.child(note(
                format!(
                    "Name: {} · Experience option: {} · Fixture acknowledgement: true",
                    c.facts[0], c.facts[3]
                ),
                k,
            ));
        }
        ats=ats.child(note("Experience must already equal the exact synthetic option 'three'; no inferred years. A completed approved /browser fixture run and original PDF/DOCX are required.",k))
   .child(Button::new(if b.ats_confirm{"Displayed fields confirmed"}else{"Confirm displayed fields and selected resume"}).pressed(b.ats_confirm).on_press(|s:&mut State|s.backend.ats_confirm=!s.backend.ats_confirm).build(k).key("ats-fields-confirm"))
   .child(action("Preview grounded manifest","ats-preview",State::preview_backend_ats,k));
    }
    if let Some(m) = &b.ats_manifest {
        ats = ats.child(note(serde_json::to_string_pretty(m).unwrap_or_default(), k));
        if b.ats_id.is_none() {
            ats = ats.child(action(
                "Propose exact local manifest",
                "ats-propose",
                State::propose_backend_ats,
                k,
            ));
        } else if !b.ats_approved && b.ats_receipt.is_none() {
            ats = ats.child(action(
                "Approve exact local manifest",
                "ats-approve",
                State::approve_backend_ats,
                k,
            ));
        } else if b.ats_approved {
            ats = ats.child(action(
                "Validate local fixture once",
                "ats-validate",
                State::validate_backend_ats,
                k,
            ));
        }
    }
    if let Some(r) = &b.ats_receipt {
        ats = ats.child(note(
            format!(
                "Local validation receipt {} · manifest {} · external submission: false",
                r.action, r.manifest_sha256
            ),
            k,
        ));
    }
    body.child(ats)
}
pub fn skill_lens(s: &State, k: &Kit) -> El {
    let b = &s.backend;
    let mut body = card("SkillLens controlled cases", k).child(action(
        "Refresh controlled benchmarks",
        "bench-refresh",
        State::refresh_backend,
        k,
    ));
    if b.owner != Some(s.active_bot_id()) {
        return body;
    }
    body = body.child(message(b, k));
    for id in &b.benchmarks {
        let id = *id;
        body = body.child(
            Button::new(format!("Open controlled benchmark {id}"))
                .on_press(move |s: &mut State| s.open_backend_benchmark(id))
                .build(k)
                .key(format!("benchmark-{id}")),
        );
    }
    if let Some(skill) = &b.skill {
        body=body.child(note(format!("Exact skill {} · {} v{}",skill.id,skill.name,skill.revision),k)).child(note(r#"Cases JSON: [{"label":"case label","input":"Exact case input","source":"Evidence reference"}]. Same reviewed provider/context in both arms; no automatic execution or scoring."#,k))
  .child(field(&b.cases,"Exact case JSON","bench-cases",|s|&mut s.backend.cases,k)).child(field(&b.rubric,"Exact scoring rubric","bench-rubric",|s|&mut s.backend.rubric,k)).child(action("Preview exact cases","bench-preview",State::preview_backend_cases,k));
        if let Some(cases) = &b.cases_preview {
            for c in cases {
                body = body.child(note(
                    format!(
                        "{} · case {} · source {} · input {}",
                        c.label,
                        c.id(),
                        c.source,
                        c.input
                    ),
                    k,
                ));
            }
            body = body
                .child(note(
                    format!(
                        "Rubric SHA256 {}",
                        crate::benchmark_store::sha(b.rubric.text.as_bytes())
                    ),
                    k,
                ))
                .child(action(
                    "Create separately reviewed run pairs",
                    "bench-create",
                    State::create_backend_benchmark,
                    k,
                ));
        }
    }
    if let Some(summary) = &b.summary {
        body = body.child(note(serde_json::to_string(summary).unwrap_or_default(), k));
    }
    for p in &b.pairs {
        body = body.child(note(
            format!(
                "{} · case {} · run {} · {}",
                p.arm,
                p.case,
                p.run.id,
                p.run.status.label()
            ),
            k,
        ));
        let run = p.run.clone();
        if matches!(
            run.status,
            crate::runs::Status::AwaitingApproval | crate::runs::Status::Approved
        ) {
            body = body.child(note(format!("Review exact proposal: {}", run.payload), k));
            if run.status == crate::runs::Status::AwaitingApproval {
                body = body.child(
                    Button::new("Approve this exact arm")
                        .on_press(move |s: &mut State| {
                            s.decide_run(&run, crate::runs::Decision::Approve)
                        })
                        .build(k)
                        .key(format!("bench-approve-{}", p.run.id)),
                );
            }
        }
        if let Some(output) = &p.run.result {
            body = body.child(note(
                format!(
                    "Output SHA256 {}\n{}",
                    p.output_hash.clone().unwrap_or_default(),
                    output
                ),
                k,
            ));
            let p = p.clone();
            let id = p.run.id;
            body = body.child(
                Button::new("Enter independent evidence-bound score")
                    .on_press(move |s: &mut State| s.begin_backend_score(p.clone()))
                    .build(k)
                    .key(format!("bench-score-{}", id)),
            );
        }
    }
    if let Some(p) = &b.score_target {
        body = body
            .child(note(
                format!(
                    "Scoring run {} · output {:?} · rubric {}",
                    p.run.id, p.output_hash, p.rubric
                ),
                k,
            ))
            .child(field(
                &b.score,
                "Score basis points 0–10000 (explicit)",
                "bench-score-value",
                |s| &mut s.backend.score,
                k,
            ))
            .child(field(
                &b.reviewer,
                "Independent reviewer identity",
                "bench-reviewer",
                |s| &mut s.backend.reviewer,
                k,
            ))
            .child(field(
                &b.score_evidence,
                "Review evidence reference",
                "bench-evidence",
                |s| &mut s.backend.score_evidence,
                k,
            ))
            .child(action(
                "Review entered score",
                "bench-score-preview",
                State::preview_backend_score,
                k,
            ));
    }
    if let Some(score) = &b.score_preview {
        body = body
            .child(note(
                serde_json::to_string_pretty(score).unwrap_or_default(),
                k,
            ))
            .child(action(
                "Save this exact score",
                "bench-score-save",
                State::save_backend_score,
                k,
            ));
    }
    if b.benchmark.is_some() {
        body = body
            .child(action(
                "Refresh outcomes and scores",
                "bench-reload",
                |s| {
                    if let Some(id) = s.backend.benchmark {
                        s.open_backend_benchmark(id);
                    }
                },
                k,
            ))
            .child(action(
                "Review preferred revision activation",
                "bench-activation-preview",
                State::preview_backend_activation,
                k,
            ));
    }
    if let Some(p) = &b.activation {
        body=body.child(note(format!("Activate {} v{} from benchmark {}. Policy: ≥3 complete independent pairs, nonnegative mean improvement, zero losses. Scores: {}. Previous selection: {:?}. Existing preferred revision controls provide rollback/deactivation.",p.procedure.name,p.procedure.revision,p.benchmark,p.scores,p.expected),k)).child(action("Apply reviewed activation","bench-activate",State::apply_backend_activation,k));
    }
    body
}
pub fn connectors(s: &State, k: &Kit) -> El {
    let b = &s.backend;
    let mut body = card("GitHub OAuth · public identity only", k).child(action(
        "Refresh connector grants",
        "oauth-refresh",
        State::refresh_backend,
        k,
    ));
    if b.owner != Some(s.active_bot_id()) {
        return body;
    }
    body=body.child(message(b,k)).child(note("Separate GitHub OAuth App registration required. No scopes, no private repository or write access. Tokens are transient; provider credentials are never reused.",k))
 .child(field(&b.github_client,"Registered GitHub OAuth client ID","oauth-client",|s|&mut s.backend.github_client,k))
 .child(Button::new(if b.oauth_consent{"Owner consent given for this client"}else{"I consent to GitHub OAuth for this client"}).pressed(b.oauth_consent).on_press(|s:&mut State|s.backend.oauth_consent=!s.backend.oauth_consent).build(k).key("oauth-consent"))
 .child(action("Begin GitHub consent","oauth-begin",State::begin_github_consent,k));
    if s.backend_busy() {
        body = body.child(note(
            "Waiting for the bounded official authorization/read response…",
            k,
        ));
    }
    if let Some(d) = &b.device {
        body = body
            .child(note(
                format!(
                    "Open {} and enter code {} in GitHub's normal browser page.",
                    d.verification_uri, d.user_code
                ),
                k,
            ))
            .child(action(
                "Open GitHub verification page",
                "oauth-open",
                State::open_github_verification,
                k,
            ))
            .child(action(
                "Check authorization",
                "oauth-poll",
                State::check_github_consent,
                k,
            ))
            .child(action(
                "Cancel authorization",
                "oauth-cancel",
                State::cancel_github_consent,
                k,
            ));
    }
    if b.session.is_some() && b.grant.is_some() {
        body = body
            .child(note(
                "OAuth authorized; identity status below is separate.",
                k,
            ))
            .child(action(
                "Review public identity read",
                "oauth-read-review",
                State::propose_github_identity,
                k,
            ));
    }
    if let Some((_, r, approved)) = &b.read_review {
        body = body.child(note(serde_json::to_string_pretty(r).unwrap_or_default(), k));
        body = body.child(if *approved {
            action(
                "Execute approved identity read once",
                "oauth-read-execute",
                State::execute_github_identity,
                k,
            )
        } else {
            action(
                "Approve exact identity read",
                "oauth-read-approve",
                State::approve_github_identity,
                k,
            )
        });
    }
    body = body.child(note(
        b.identity
            .as_ref()
            .map(|v| format!("Verified API identity: {v}"))
            .unwrap_or_else(|| "No current API identity verified.".into()),
        k,
    ));
    for g in &b.grants {
        body = body.child(note(
            format!(
                "Local grant {} · revision {} · {}",
                g.id,
                g.revision,
                if g.active {
                    "eligible; matching transient session required"
                } else {
                    "revoked"
                }
            ),
            k,
        ));
        if g.active {
            let g = g.clone();
            let id = g.id;
            body = body.child(
                Button::new("Review local revocation")
                    .on_press(move |s: &mut State| s.backend.revoke_review = Some(g.clone()))
                    .build(k)
                    .key(format!("oauth-revoke-review-{}", id)),
            );
        }
    }
    if b.revoke_review.is_some() {
        body=body.child(note("Revokes local access and queued reviews. Provider-side revocation uses GitHub's normal application settings.",k)).child(action("Confirm exact local revocation","oauth-revoke",State::revoke_backend_connector,k));
    }
    for p in [
        crate::connector_contracts::Provider::Gmail,
        crate::connector_contracts::Provider::Calendar,
        crate::connector_contracts::Provider::Drive,
        crate::connector_contracts::Provider::Slack,
    ] {
        let c = p.contract();
        body=body.child(note(format!("{} · {} · requested scopes {} · Not connected. {}",c.name,if c.configured(){"registration present"}else{"registration unavailable"},c.scopes.join(", "),if c.broker_required{"Approved token broker and OIDC identity verification required before activation."}else{"Native PKCE/loopback registration and consent required before activation."}),k));
    }
    body
}

#[cfg(test)]
mod native_tests {
    use super::*;
    use rune::{Cx, Env, Runtime};
    fn page(s: &State, _: &mut Cx<State>) -> El {
        connectors(s, &s.appearance.kit(false))
    }
    fn click(r: &mut Runtime<State>, key: &str) {
        let (x, y) = r
            .find(key)
            .unwrap_or_else(|| panic!("Missing native control {key}"));
        r.pointer_move(x, y);
        r.frame(0.);
        r.pointer_down(x, y);
        r.pointer_up(x, y);
        r.frame(0.);
    }
    #[test]
    fn rune_controls_require_consent_and_keep_unconfigured_providers_disconnected() {
        let mut state = State::default();
        state.refresh_backend();
        let mut runtime = Runtime::new(
            state,
            page,
            (1100., 2200.),
            Env {
                system_dark: false,
                scale: 1.,
            },
        );
        runtime.frame(0.);
        assert!(runtime.find("oauth-client").is_some());
        assert!(runtime.find("oauth-begin").is_some());
        assert!(runtime.state.backend.session.is_none());
        click(&mut runtime, "oauth-consent");
        assert!(runtime.state.backend.oauth_consent);
        click(&mut runtime, "oauth-consent");
        assert!(!runtime.state.backend.oauth_consent);
        assert!(!runtime.state.backend_busy());
    }
}

#[cfg(test)]
mod native_case_tests {
    use super::*;
    use crate::{
        runs::{self, Decision, Execution, Operation, Status},
        skill_benchmark::Case,
        storage::Store,
    };
    use rune::{Cx, Env, Runtime};
    fn page(s: &State, _: &mut Cx<State>) -> El {
        skill_lens(s, &s.appearance.kit(false))
    }
    fn click(r: &mut Runtime<State>, key: &str) {
        let (x, y) = r
            .find(key)
            .unwrap_or_else(|| panic!("Missing native control {key}"));
        r.pointer_move(x, y);
        r.frame(0.);
        r.pointer_down(x, y);
        r.pointer_up(x, y);
        r.frame(0.);
    }
    #[test]
    fn native_case_creation_individual_approval_and_explicit_score_use_real_store() {
        let path = std::env::temp_dir().join(format!(
            "tara-native-cases-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        let store = state.store.as_mut().unwrap();
        let source = store
            .intelligence_write(|tx| {
                runs::insert_proposal(
                    tx,
                    0,
                    chat,
                    Operation::Reason,
                    "Synthetic skill source",
                    None,
                )
            })
            .unwrap();
        store.decide_run(0, &source, Decision::Approve).unwrap();
        let Execution::Reason { run, claim } = store.execute_run().unwrap() else {
            panic!()
        };
        store
            .finish_run(run.id, &claim, &Ok("Synthetic skill output".into()), false)
            .unwrap();
        let source = store.runs().unwrap().remove(0);
        store
            .save_skill(0, &source, "Native case fixture", "Read the exact case.")
            .unwrap();
        let skill = store.procedures(0).unwrap().remove(0);
        state.begin_benchmark(skill);
        let mut r = Runtime::new(
            state,
            page,
            (1100., 2600.),
            Env {
                system_dark: false,
                scale: 1.,
            },
        );
        r.frame(0.);
        r.state.backend.cases.replace_text(
            &serde_json::to_string(&vec![Case {
                label: "Native fixture".into(),
                input: "Synthetic paired input".into(),
                source: "synthetic:native-v1".into(),
            }])
            .unwrap(),
        );
        r.state.backend.rubric.replace_text("Synthetic test rubric");
        r.frame(0.);
        click(&mut r, "bench-preview");
        assert!(r.state.backend.cases_preview.is_some());
        click(&mut r, "bench-create");
        let id = r.state.backend.benchmark.unwrap();
        let pairs = r
            .state
            .store
            .as_mut()
            .unwrap()
            .benchmark_pairs(0, id)
            .unwrap();
        assert_eq!(pairs.len(), 2);
        assert!(
            pairs
                .iter()
                .all(|p| p.run.status == Status::AwaitingApproval)
        );
        let baseline = pairs.iter().find(|p| p.arm == "Baseline").unwrap();
        click(&mut r, &format!("bench-approve-{}", baseline.run.id));
        let store = r.state.store.as_mut().unwrap();
        assert_eq!(
            store
                .runs()
                .unwrap()
                .iter()
                .filter(|p| p.status == Status::Approved)
                .count(),
            1
        );
        let Execution::Reason { run, claim } = store.execute_run().unwrap() else {
            panic!()
        };
        store
            .finish_run(
                run.id,
                &claim,
                &Ok("Synthetic native scored output".into()),
                false,
            )
            .unwrap();
        click(&mut r, "bench-reload");
        click(&mut r, &format!("bench-score-{}", run.id));
        r.state.backend.score.replace_text("6000");
        r.state
            .backend
            .reviewer
            .replace_text("Independent synthetic reviewer");
        r.state
            .backend
            .score_evidence
            .replace_text("Synthetic native test review only");
        r.frame(0.);
        click(&mut r, "bench-score-preview");
        assert_eq!(r.state.backend.score_preview.as_ref().unwrap().score, 6000);
        click(&mut r, "bench-score-save");
        assert!(r.state.backend.activation.is_none());
        assert_eq!(
            r.state
                .store
                .as_mut()
                .unwrap()
                .benchmark_summary(0, id)
                .unwrap()
                .missing_pairs,
            1
        );
        drop(r);
        std::fs::remove_file(path).unwrap();
    }
}
