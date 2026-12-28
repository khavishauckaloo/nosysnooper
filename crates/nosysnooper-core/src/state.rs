use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "name", rename_all = "snake_case")]
pub enum ProtectionState {
    Disarmed,
    Arming,
    Armed,
    Triggered,
    Alerting,
    /// Armed by the user but not fully working. Never reported as `Armed`.
    Degraded { reason: String },
}

/// Holds the two facts that matter (did the user arm, can input be read) and
/// derives the state from them, so "Armed while broken" cannot be expressed.
#[derive(Debug, Default)]
pub struct StateMachine {
    arming: bool,
    armed: bool,
    fault: Option<String>,
    phase: Phase,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
enum Phase {
    #[default]
    Watching,
    Triggered,
    Alerting,
}

impl StateMachine {
    pub fn state(&self) -> ProtectionState {
        if self.arming {
            return ProtectionState::Arming;
        }
        if !self.armed {
            return ProtectionState::Disarmed;
        }
        match (self.phase, &self.fault) {
            (_, Some(reason)) => ProtectionState::Degraded { reason: reason.clone() },
            (Phase::Triggered, _) => ProtectionState::Triggered,
            (Phase::Alerting, _) => ProtectionState::Alerting,
            _ => ProtectionState::Armed,
        }
    }

    pub fn is_armed(&self) -> bool {
        self.armed
    }

    pub fn begin_arming(&mut self) -> Result<(), &'static str> {
        if self.armed || self.arming {
            return Err("Protection is already on");
        }
        self.arming = true;
        Ok(())
    }

    pub fn finish_arming(&mut self, ok: bool) {
        if self.arming {
            self.arming = false;
            self.armed = ok;
            self.phase = Phase::Watching;
        }
    }

    pub fn disarm(&mut self) {
        self.arming = false;
        self.armed = false;
        self.phase = Phase::Watching;
    }

    pub fn set_fault(&mut self, fault: Option<String>) {
        self.fault = fault;
    }

    pub fn triggered(&mut self) {
        if self.armed {
            self.phase = Phase::Triggered;
        }
    }

    pub fn alerting(&mut self) {
        if self.armed {
            self.phase = Phase::Alerting;
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_cycle() {
        let mut m = StateMachine::default();
        assert_eq!(m.state(), ProtectionState::Disarmed);
        m.begin_arming().unwrap();
        assert_eq!(m.state(), ProtectionState::Arming);
        m.finish_arming(true);
        m.triggered();
        assert_eq!(m.state(), ProtectionState::Triggered);
        m.alerting();
        assert_eq!(m.state(), ProtectionState::Alerting);
        m.disarm();
        assert_eq!(m.state(), ProtectionState::Disarmed);
    }

    #[test]
    fn fault_is_never_shown_as_armed() {
        let mut m = StateMachine::default();
        m.begin_arming().unwrap();
        m.finish_arming(true);
        m.set_fault(Some("input service stopped".into()));
        assert!(matches!(m.state(), ProtectionState::Degraded { .. }));
        m.triggered();
        assert!(matches!(m.state(), ProtectionState::Degraded { .. }));
        assert!(m.begin_arming().is_err());
    }

    #[test]
    fn failed_arming_stays_disarmed_and_triggers_are_ignored() {
        let mut m = StateMachine::default();
        m.begin_arming().unwrap();
        m.finish_arming(false);
        m.triggered();
        assert_eq!(m.state(), ProtectionState::Disarmed);
    }
}
