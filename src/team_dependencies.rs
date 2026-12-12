//! Bounded, inert dependency snapshots. Readiness is not approval or dispatch.
//! The caller owns stable IDs, recorded states, persistence and authorization.

pub const MAX_NODES: usize = 12;
pub const MAX_CAPACITY: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskState {
    Pending,
    AwaitingApproval,
    Running,
    Completed,
    Failed,
    Denied,
    Cancelled,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub id: i64,
    pub assigned_agent_id: i64,
    pub assigned_chat_id: i64,
    pub dependencies: Vec<i64>,
    pub state: TaskState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GraphError {
    TooManyNodes,
    InvalidTaskId(i64),
    InvalidAssignment(i64),
    DuplicateTaskId(i64),
    TooManyDependencies(i64),
    SelfDependency(i64),
    DuplicateDependency { task_id: i64, dependency_id: i64 },
    MissingDependency { task_id: i64, dependency_id: i64 },
    Cycle,
    InvalidCapacity(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrerequisiteStatus {
    pub task_id: i64,
    pub state: TaskState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockedTask {
    pub task_id: i64,
    /// Direct prerequisites whose recorded state is not Completed, ordered by ID.
    pub unresolved: Vec<PrerequisiteStatus>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Readiness {
    pub ready_ids: Vec<i64>,
    /// Only Pending tasks with unresolved prerequisites. Capacity-deferred tasks
    /// and non-Pending tasks are not classified as dependency-blocked.
    pub blocked: Vec<BlockedTask>,
    pub completed_count: usize,
}

/// Accepts an empty graph. Validates structure independently of recorded states.
/// At most 12 nodes and 11 distinct dependencies per node are inspected.
pub fn validate_graph(nodes: &[Node]) -> Result<(), GraphError> {
    if nodes.len() > MAX_NODES {
        return Err(GraphError::TooManyNodes);
    }
    for (index, node) in nodes.iter().enumerate() {
        if node.id <= 0 {
            return Err(GraphError::InvalidTaskId(node.id));
        }
        if node.assigned_agent_id <= 0 || node.assigned_chat_id <= 0 {
            return Err(GraphError::InvalidAssignment(node.id));
        }
        if nodes[..index].iter().any(|prior| prior.id == node.id) {
            return Err(GraphError::DuplicateTaskId(node.id));
        }
        if node.dependencies.len() >= MAX_NODES {
            return Err(GraphError::TooManyDependencies(node.id));
        }
        for (edge, &dependency_id) in node.dependencies.iter().enumerate() {
            if dependency_id == node.id {
                return Err(GraphError::SelfDependency(node.id));
            }
            if node.dependencies[..edge].contains(&dependency_id) {
                return Err(GraphError::DuplicateDependency {
                    task_id: node.id,
                    dependency_id,
                });
            }
            if !nodes.iter().any(|other| other.id == dependency_id) {
                return Err(GraphError::MissingDependency {
                    task_id: node.id,
                    dependency_id,
                });
            }
        }
    }

    // Structural topological elimination, never inferred from task completion.
    let mut removed = [false; MAX_NODES];
    for _ in 0..nodes.len() {
        let next = nodes.iter().enumerate().position(|(index, node)| {
            !removed[index]
                && node.dependencies.iter().all(|id| {
                    nodes
                        .iter()
                        .enumerate()
                        .any(|(index, other)| other.id == *id && removed[index])
                })
        });
        match next {
            Some(index) => removed[index] = true,
            None => return Err(GraphError::Cycle),
        }
    }
    Ok(())
}

/// Returns an ID-ordered snapshot without mutating states or reserving slots.
/// `capacity` is the caller's available slots (0..=4), not a total concurrency
/// limit: the caller accounts for existing Running work. Only Pending nodes
/// with every direct prerequisite Completed qualify, including dependency-free
/// nodes. Unknown outcomes never qualify and never satisfy prerequisites.
pub fn execution_readiness(nodes: &[Node], capacity: usize) -> Result<Readiness, GraphError> {
    if capacity > MAX_CAPACITY {
        return Err(GraphError::InvalidCapacity(capacity));
    }
    validate_graph(nodes)?;
    let mut ordered: Vec<&Node> = nodes.iter().collect();
    ordered.sort_unstable_by_key(|node| node.id);
    let mut result = Readiness::default();
    for node in &ordered {
        if node.state == TaskState::Completed {
            result.completed_count += 1;
        }
        if node.state != TaskState::Pending {
            continue;
        }
        let unresolved: Vec<_> = ordered
            .iter()
            .filter(|dependency| {
                node.dependencies.contains(&dependency.id)
                    && dependency.state != TaskState::Completed
            })
            .map(|dependency| PrerequisiteStatus {
                task_id: dependency.id,
                state: dependency.state,
            })
            .collect();
        if !unresolved.is_empty() {
            result.blocked.push(BlockedTask {
                task_id: node.id,
                unresolved,
            });
        } else if result.ready_ids.len() < capacity {
            result.ready_ids.push(node.id);
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::{TaskState::*, *};

    fn node(id: i64, dependencies: &[i64], state: TaskState) -> Node {
        Node {
            id,
            assigned_agent_id: 21,
            assigned_chat_id: 31,
            dependencies: dependencies.to_vec(),
            state,
        }
    }

    #[test]
    fn rejects_cycles_even_when_recorded_completed() {
        let graph = [
            node(1, &[], Completed),
            node(2, &[3], Completed),
            node(3, &[4], Completed),
            node(4, &[2], Completed),
        ];
        assert_eq!(validate_graph(&graph), Err(GraphError::Cycle));
        assert_eq!(execution_readiness(&graph, 0), Err(GraphError::Cycle));
    }

    #[test]
    fn diamond_waits_for_both_branches_and_reports_direct_statuses() {
        let mut graph = [
            node(4, &[3, 2], Pending),
            node(3, &[1], Pending),
            node(1, &[], Completed),
            node(2, &[1], Pending),
        ];
        let first = execution_readiness(&graph, 4).unwrap();
        assert_eq!(first.ready_ids, [2, 3]);
        assert_eq!(first.completed_count, 1);
        assert_eq!(
            first.blocked,
            [BlockedTask {
                task_id: 4,
                unresolved: vec![
                    PrerequisiteStatus {
                        task_id: 2,
                        state: Pending
                    },
                    PrerequisiteStatus {
                        task_id: 3,
                        state: Pending
                    },
                ],
            }]
        );
        graph[3].state = Completed;
        assert_eq!(execution_readiness(&graph, 4).unwrap().ready_ids, [3]);
        graph[1].state = Completed;
        let final_step = execution_readiness(&graph, 4).unwrap();
        assert_eq!(final_step.ready_ids, [4]);
        assert!(final_step.blocked.is_empty());
        assert_eq!(final_step.completed_count, 3);
        graph.reverse();
        assert_eq!(execution_readiness(&graph, 4).unwrap(), final_step);
    }

    #[test]
    fn rejects_missing_self_and_duplicate_edges() {
        assert_eq!(
            validate_graph(&[node(1, &[99], Pending)]),
            Err(GraphError::MissingDependency {
                task_id: 1,
                dependency_id: 99
            })
        );
        assert_eq!(
            validate_graph(&[node(1, &[1], Pending)]),
            Err(GraphError::SelfDependency(1))
        );
        assert_eq!(
            validate_graph(&[node(1, &[], Pending), node(2, &[1, 1], Pending)]),
            Err(GraphError::DuplicateDependency {
                task_id: 2,
                dependency_id: 1
            })
        );
        assert!(execution_readiness(&[node(1, &[99], Pending)], 4).is_err());
    }

    #[test]
    fn unknown_is_never_retried_and_blocks_dependents() {
        let graph = [node(7, &[9], Pending), node(9, &[], Unknown)];
        let before = graph.clone();
        let result = execution_readiness(&graph, 4).unwrap();
        assert!(result.ready_ids.is_empty());
        assert_eq!(result.completed_count, 0);
        assert_eq!(
            result.blocked,
            [BlockedTask {
                task_id: 7,
                unresolved: vec![PrerequisiteStatus {
                    task_id: 9,
                    state: Unknown
                }],
            }]
        );
        assert_eq!(execution_readiness(&graph, 4).unwrap(), result);
        assert_eq!(graph, before);
    }

    #[test]
    fn capacity_bounds_sorted_ready_ids_without_changing_blockers() {
        let graph: Vec<_> = (1..=MAX_NODES as i64)
            .rev()
            .map(|id| node(id, &[], Pending))
            .collect();
        for capacity in 0..=MAX_CAPACITY {
            let result = execution_readiness(&graph, capacity).unwrap();
            assert_eq!(result.ready_ids, (1..=capacity as i64).collect::<Vec<_>>());
            assert!(result.blocked.is_empty());
        }
        assert_eq!(
            execution_readiness(&graph, 5),
            Err(GraphError::InvalidCapacity(5))
        );
        assert_eq!(execution_readiness(&[], 0), Ok(Readiness::default()));
        let graph = [node(2, &[1], Pending), node(1, &[], Running)];
        assert_eq!(
            execution_readiness(&graph, 0).unwrap().blocked,
            execution_readiness(&graph, 4).unwrap().blocked
        );
    }

    #[test]
    fn only_completed_satisfies_edges_and_only_pending_can_be_ready() {
        for state in [
            Pending,
            AwaitingApproval,
            Running,
            Completed,
            Failed,
            Denied,
            Cancelled,
            Unknown,
        ] {
            let graph = [node(1, &[], state), node(2, &[1], Pending)];
            let result = execution_readiness(&graph, 4).unwrap();
            assert_eq!(result.completed_count, usize::from(state == Completed));
            match state {
                Completed => {
                    assert_eq!(result.ready_ids, [2]);
                    assert!(result.blocked.is_empty());
                }
                _ => {
                    assert_eq!(
                        result.ready_ids,
                        if state == Pending { vec![1] } else { vec![] }
                    );
                    assert_eq!(
                        result.blocked[0].unresolved,
                        [PrerequisiteStatus { task_id: 1, state }]
                    );
                }
            }
        }
    }

    #[test]
    fn enforces_node_edge_and_identity_bounds() {
        assert_eq!(validate_graph(&[]), Ok(()));
        let graph: Vec<_> = (1..=12)
            .map(|id| node(id, &(1..id).collect::<Vec<_>>(), Pending))
            .collect();
        assert_eq!(validate_graph(&graph), Ok(()));
        assert_eq!(
            validate_graph(&vec![node(1, &[], Pending); 13]),
            Err(GraphError::TooManyNodes)
        );
        assert_eq!(
            validate_graph(&[node(1, &[2; 12], Pending)]),
            Err(GraphError::TooManyDependencies(1))
        );
        for id in [0, -1] {
            assert_eq!(
                validate_graph(&[node(id, &[], Pending)]),
                Err(GraphError::InvalidTaskId(id))
            );
        }
        assert_eq!(
            validate_graph(&[node(1, &[], Pending), node(1, &[], Completed)]),
            Err(GraphError::DuplicateTaskId(1))
        );
        for (agent, chat) in [(0, 31), (-1, 31), (21, 0), (21, -1)] {
            let mut invalid = node(1, &[], Pending);
            invalid.assigned_agent_id = agent;
            invalid.assigned_chat_id = chat;
            assert_eq!(
                validate_graph(&[invalid]),
                Err(GraphError::InvalidAssignment(1))
            );
        }
    }
}
