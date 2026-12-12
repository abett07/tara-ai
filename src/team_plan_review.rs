//! Validates inert team plan data; no delegation, approval, or task execution.

use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Recipient {
    pub agent_id: i64,
    pub chat_id: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProposedTask<'a> {
    pub id: i64,
    pub recipient: Recipient,
    pub text: &'a str,
    pub dependencies: &'a [i64],
}

pub fn validate_plan(
    tasks: &[ProposedTask<'_>],
    allowlist: &[Recipient],
) -> Result<(), &'static str> {
    if !(1..=12).contains(&tasks.len()) || allowlist.len() > 128 {
        return Err("invalid task or recipient count");
    }
    let mut allowed = BTreeSet::new();
    for &recipient in allowlist {
        if recipient.agent_id < 0 || recipient.chat_id <= 0 || !allowed.insert(recipient) {
            return Err("invalid or duplicate recipient");
        }
    }
    let mut positions = BTreeMap::new();
    for (index, task) in tasks.iter().enumerate() {
        if task.id <= 0 || positions.insert(task.id, index).is_some() {
            return Err("task IDs must be positive and unique");
        }
        if !allowed.contains(&task.recipient) {
            return Err("recipient pair is not eligible");
        }
        if task.text.len() > 2000
            || task.text.trim().is_empty()
            || task
                .text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
        {
            return Err("invalid task text");
        }
    }

    let mut masks = [0u16; 12];
    for (index, task) in tasks.iter().enumerate() {
        if task.dependencies.len() >= tasks.len() {
            return Err("too many dependencies");
        }
        for dependency in task.dependencies {
            let &target = positions.get(dependency).ok_or("missing dependency")?;
            let bit = 1u16 << target;
            if index == target || masks[index] & bit != 0 {
                return Err("self or duplicate dependency");
            }
            masks[index] |= bit;
        }
    }
    // Repeatedly remove a node with no remaining prerequisites. Each bit names
    // one of at most twelve validated positions. This does not queue any task.
    let mut remaining = (1u16 << tasks.len()) - 1;
    while remaining != 0 {
        let before = remaining;
        for (index, mask) in masks[..tasks.len()].iter().enumerate() {
            if remaining & mask == 0 {
                remaining &= !(1u16 << index);
            }
        }
        if remaining == before {
            return Err("dependency cycle");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: Recipient = Recipient {
        agent_id: 0,
        chat_id: 9,
    };
    const B: Recipient = Recipient {
        agent_id: 2,
        chat_id: 6,
    };
    fn task(id: i64, recipient: Recipient, dependencies: &[i64]) -> ProposedTask<'_> {
        ProposedTask {
            id,
            recipient,
            text: "Prepare a draft",
            dependencies,
        }
    }

    #[test]
    fn accepts_an_unsorted_diamond_with_explicit_recipients() {
        let tasks = [
            task(4, A, &[2, 3]),
            task(3, B, &[1]),
            task(1, A, &[]),
            task(2, B, &[1]),
        ];
        assert_eq!(validate_plan(&tasks, &[A, B]), Ok(()));
        assert!(validate_plan(&tasks, &[A]).is_err());
        assert!(
            validate_plan(
                &tasks,
                &[
                    A,
                    Recipient {
                        chat_id: B.chat_id,
                        ..A
                    }
                ]
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_malformed_graphs_and_cycles() {
        for deps in [&[1][..], &[9][..], &[2, 2][..]] {
            assert!(
                validate_plan(&[task(1, A, deps), task(2, A, &[]), task(3, A, &[])], &[A]).is_err()
            );
        }
        assert!(validate_plan(&[task(1, A, &[2]), task(2, A, &[1])], &[A]).is_err());
        assert!(validate_plan(&[task(1, A, &[]), task(1, A, &[])], &[A]).is_err());
        assert!(validate_plan(&[task(0, A, &[])], &[A]).is_err());
    }

    #[test]
    fn bounds_lists_and_task_content() {
        assert!(validate_plan(&[], &[A]).is_err());
        assert!(validate_plan(&[task(1, A, &[]); 13], &[A]).is_err());
        assert!(validate_plan(&[task(1, A, &[])], &[A; 129]).is_err());
        for text in [" ", "bad\0text", &"é".repeat(1001)] {
            assert!(
                validate_plan(
                    &[ProposedTask {
                        text,
                        ..task(1, A, &[])
                    }],
                    &[A]
                )
                .is_err()
            );
        }
    }
}
