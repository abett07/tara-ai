//! Native fail-closed gate for the semantic fixture action contract.
//! A closed descriptor is not trusted session evidence. No existing worker emits
//! the required authenticated manifest, monotonic lease and durable claim record.
//! Until that transport is separately accepted, no review or dispatch is created.
use crate::browser_input_event::{FixtureAction, FixtureField, FixtureTarget, FixtureValue};
pub const STATUS: &str = "Blocked: the worker has no accepted semantic target manifest, exact document/lease/control revision evidence or durable one-use action claim ledger. Enforcing browser isolation is unverified. No automated click, type, scroll or fill request can be dispatched from this contract.";
fn descriptor(command: &str) -> Option<FixtureAction> {
    match command {
        "/browser action click-inert" => Some(FixtureAction::Click {
            target: FixtureTarget::InertButton,
        }),
        "/browser action type-synthetic" => Some(FixtureAction::Type {
            target: FixtureTarget::Name,
            value: FixtureValue::SyntheticName,
        }),
        "/browser action scroll-down" => Some(FixtureAction::Scroll {
            target: FixtureTarget::ScrollArea,
            delta_y: 120,
        }),
        "/browser action fill-synthetic" => Some(FixtureAction::FillForm {
            fields: vec![
                FixtureField {
                    target: FixtureTarget::Name,
                    value: FixtureValue::SyntheticName,
                },
                FixtureField {
                    target: FixtureTarget::Experience,
                    value: FixtureValue::ThreeYears,
                },
                FixtureField {
                    target: FixtureTarget::Reviewed,
                    value: FixtureValue::Checked(true),
                },
            ],
        }),
        _ => None,
    }
}
pub fn blocked_request(command: &str) -> &'static str {
    if descriptor(command).is_none() {
        "Unsupported semantic browser action. No proposal, provider message, transport or input."
    } else {
        STATUS
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_closed_descriptors_remain_blocked_without_authoritative_worker() {
        for x in [
            "/browser action click-inert",
            "/browser action type-synthetic",
            "/browser action scroll-down",
            "/browser action fill-synthetic",
        ] {
            assert!(descriptor(x).is_some());
            assert_eq!(blocked_request(x), STATUS);
        }
        for x in [
            "/browser action",
            "/browser action click 12 30",
            "/browser action type password",
            "/browser action goto https://example.com",
            "/browser action fill-synthetic extra",
        ] {
            assert!(descriptor(x).is_none());
            assert_ne!(blocked_request(x), STATUS);
        }
    }
}
