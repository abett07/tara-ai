//! Bounded foreground supervisor reusing the application's exact approved run engine.
use std::{
    path::Path,
    time::{Duration, Instant},
};
pub fn run(path: &Path, seconds: u64, once: bool, execute: bool) -> Result<(), ()> {
    if !(1..=3600).contains(&seconds) || !path.is_absolute() || !path.is_file() {
        return Err(());
    }
    let store = crate::storage::Store::open_scheduler(path).map_err(|_| ())?;
    let mut state = crate::app::State::from_store(store).map_err(|_| ())?;
    let end = Instant::now() + Duration::from_secs(seconds);
    loop {
        state.foreground_step(execute);
        if once || Instant::now() >= end {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    state.foreground_step(false);
    state.foreground_stop();
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn foreground_proposes_only_by_default_and_executes_only_existing_approvals() {
        use crate::{
            app::State,
            runs::{Decision, Operation, Status},
            storage::Store,
        };
        let path = std::env::temp_dir().join(format!(
            "tara-supervisor-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        let mut store = state.store.unwrap();
        let proposal = store
            .intelligence_write(|tx| {
                crate::runs::insert_proposal(
                    tx,
                    0,
                    chat,
                    Operation::DraftNote,
                    "Synthetic foreground note",
                    None,
                )
            })
            .unwrap();
        drop(store);
        run(&path, 1, true, true).unwrap();
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let mut store = state.store.unwrap();
        assert_eq!(store.runs().unwrap()[0].status, Status::AwaitingApproval);
        store.decide_run(0, &proposal, Decision::Approve).unwrap();
        drop(store);
        run(&path, 1, true, false).unwrap();
        let store = Store::open(&path).unwrap();
        assert_eq!(store.runs().unwrap()[0].status, Status::Approved);
        drop(store);
        run(&path, 1, true, true).unwrap();
        let store = Store::open(&path).unwrap();
        assert_eq!(store.runs().unwrap()[0].status, Status::Completed);
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
}
