//! Display installation, configuration and observation independently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    Active { pid: u32, started_at: i64, at: i64 },
    Inactive { at: i64 },
    Unknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heartbeat {
    pub workspace_id: i64,
    pub pid: u32,
    pub at: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub workspace_id: i64,
    pub configured: Option<bool>,
    pub installed: Option<bool>,
    pub enabled: Option<bool>,
    pub service: Service,
    pub heartbeat: Option<Heartbeat>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observed {
    Active { pid: u32 },
    Inactive,
    Unknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card {
    pub snapshot: Snapshot,
    pub observed: Observed,
    pub heartbeat_age_seconds: Option<i64>,
}

pub fn worker_card(selected: i64, now: i64, s: Snapshot) -> Result<Card, &'static str> {
    if selected <= 0 || s.workspace_id != selected || now < 0 {
        return Err("invalid selected workspace or time");
    }
    let age = |at| {
        if (1..=now).contains(&at) {
            Ok(now - at)
        } else {
            Err("invalid observation time")
        }
    };
    let heartbeat_age_seconds = if let Some(h) = s.heartbeat {
        if h.workspace_id != selected || h.pid == 0 {
            return Err("foreign or invalid heartbeat");
        }
        Some(age(h.at)?)
    } else {
        None
    };
    let observed = match s.service {
        Service::Active {
            pid,
            started_at,
            at,
        } => {
            let service_age = age(at)?;
            if pid == 0 || !(1..=at).contains(&started_at) {
                return Err("invalid main PID or process start evidence");
            }
            if service_age <= 20
                && heartbeat_age_seconds.is_some_and(|a| a <= 20)
                && s.heartbeat
                    .is_some_and(|h| h.pid == pid && h.at >= started_at)
                && s.installed != Some(false)
                && s.configured != Some(false)
            {
                Observed::Active { pid }
            } else {
                Observed::Unknown
            }
        }
        Service::Inactive { at } if age(at)? <= 20 => Observed::Inactive,
        _ => Observed::Unknown,
    };
    Ok(Card {
        snapshot: s,
        observed,
        heartbeat_age_seconds,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: Snapshot = Snapshot {
        workspace_id: 1,
        configured: Some(true),
        installed: Some(true),
        enabled: Some(false),
        service: Service::Active {
            pid: 4,
            started_at: 18,
            at: 20,
        },
        heartbeat: Some(Heartbeat {
            workspace_id: 1,
            pid: 4,
            at: 19,
        }),
    };
    #[test]
    fn observed_activity_can_be_recent_even_if_not_enabled_on_login() {
        let c = worker_card(1, 21, S).unwrap();
        assert_eq!(c.observed, Observed::Active { pid: 4 });
        assert_eq!(c.snapshot.enabled, Some(false));
        assert_eq!(c.heartbeat_age_seconds, Some(2));
    }
    #[test]
    fn stale_missing_or_wrong_pid_does_not_prove_activity() {
        let wrong = Heartbeat {
            pid: 5,
            ..S.heartbeat.unwrap()
        };
        let s = Snapshot {
            heartbeat: Some(wrong),
            ..S
        };
        assert_eq!(worker_card(1, 21, s).unwrap().observed, Observed::Unknown);
        assert_eq!(worker_card(1, 40, S).unwrap().observed, Observed::Unknown);
        assert!(worker_card(2, 21, S).is_err());
        let reused = Service::Active {
            pid: 4,
            started_at: 20,
            at: 20,
        };
        let restarted = Snapshot {
            service: reused,
            ..S
        };
        assert_eq!(
            worker_card(1, 21, restarted).unwrap().observed,
            Observed::Unknown
        );
    }
}
