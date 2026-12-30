//! Short-term bounded conversational memory and lap-scoped radio silence control.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::ai::intent_parser::IntentType;
use crate::core::models::now_ms;

const MAX_MEMORY_TURNS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ConversationTopic {
    Fuel,
    Tyres,
    Pace,
    PitStop,
    Setup,
    Track,
    Position,
    General,
}

impl ConversationTopic {
    pub fn from_intent(intent: IntentType) -> Self {
        match intent {
            IntentType::FuelRemaining | IntentType::LapsRemaining | IntentType::FuelSaveQuery => {
                Self::Fuel
            }
            IntentType::TyreStatus
            | IntentType::TyrePressuresStatus
            | IntentType::TyreStintLifeQuery => Self::Tyres,
            IntentType::TrackConditionsStatus => Self::Track,
            IntentType::PaceAnalysis
            | IntentType::LapTimeStatus
            | IntentType::CornerTimeLoss
            | IntentType::SegmentTimeLoss
            | IntentType::TrackBenchmarkStatus => Self::Pace,
            IntentType::PreparePitStop
            | IntentType::ApplyStrategyPitCommand
            | IntentType::ConfirmPitStop
            | IntentType::CancelPitStop
            | IntentType::PitRecommendation
            | IntentType::PitPlanStatus
            | IntentType::OptimalStrategyQuery => Self::PitStop,
            IntentType::ActiveSetupStatus => Self::Setup,
            IntentType::PositionStatus | IntentType::GapStatus | IntentType::SessionRemaining => {
                Self::Position
            }
            _ => Self::General,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationTurn {
    pub role: String,
    pub text: String,
    pub intent: String,
    pub timestamp_ms: i64,
}

#[derive(Debug, Default)]
pub struct ConversationMemory {
    turns: VecDeque<ConversationTurn>,
    last_engineer_reply: Option<String>,
    last_topic: Option<ConversationTopic>,
    silence_until_lap: Option<i32>,
    silence_indefinite: bool,
}

impl ConversationMemory {
    pub fn record_driver_turn(&mut self, text: &str, intent: IntentType) {
        self.push_turn("driver", text, intent.as_str());
    }

    pub fn record_engineer_reply(&mut self, reply: &str, intent: IntentType) {
        let trimmed = reply.trim();
        if trimmed.is_empty() {
            return;
        }
        if intent != IntentType::RepeatLastMessage {
            self.last_engineer_reply = Some(trimmed.to_string());
        }
        let topic = ConversationTopic::from_intent(intent);
        if topic != ConversationTopic::General {
            self.last_topic = Some(topic);
        }
        self.push_turn("engineer", trimmed, intent.as_str());
    }

    fn push_turn(&mut self, role: &str, text: &str, intent: &str) {
        if self.turns.len() >= MAX_MEMORY_TURNS {
            self.turns.pop_front();
        }
        self.turns.push_back(ConversationTurn {
            role: role.to_string(),
            text: text.trim().to_string(),
            intent: intent.to_string(),
            timestamp_ms: now_ms(),
        });
    }

    pub fn last_engineer_reply(&self) -> Option<&str> {
        self.last_engineer_reply.as_deref()
    }

    pub fn last_topic(&self) -> Option<ConversationTopic> {
        self.last_topic
    }

    pub fn recent_turns(&self) -> Vec<ConversationTurn> {
        self.turns.iter().cloned().collect()
    }

    pub fn activate_silence(&mut self, current_completed_laps: i32, duration_laps: Option<i32>) {
        match duration_laps.filter(|&n| n > 0) {
            Some(laps) => {
                self.silence_indefinite = false;
                self.silence_until_lap = Some(current_completed_laps.max(0) + laps);
            }
            None => {
                self.silence_indefinite = true;
                self.silence_until_lap = None;
            }
        }
    }

    pub fn clear_silence(&mut self) {
        self.silence_indefinite = false;
        self.silence_until_lap = None;
    }

    /// Advances lap counter and expires temporary radio silence when the lap target is reached.
    /// Returns `true` if a timed silence just ended on this lap crossing.
    pub fn on_lap_completed(&mut self, completed_laps: i32) -> bool {
        if let Some(until) = self.silence_until_lap {
            if completed_laps >= until {
                self.silence_until_lap = None;
                return true;
            }
        }
        false
    }

    pub fn is_silenced(&self, current_completed_laps: i32) -> bool {
        if self.silence_indefinite {
            return true;
        }
        self.silence_until_lap
            .is_some_and(|until| current_completed_laps < until)
    }

    pub fn silence_remaining_laps(&self, current_completed_laps: i32) -> Option<i32> {
        if self.silence_indefinite {
            return None;
        }
        self.silence_until_lap
            .map(|until| (until - current_completed_laps).max(0))
            .filter(|&rem| rem > 0)
    }

    pub fn silence_status_label(&self, current_completed_laps: i32) -> Option<String> {
        if self.silence_indefinite {
            return Some("Silencio activo".to_string());
        }
        self.silence_remaining_laps(current_completed_laps).map(|rem| {
            if rem == 1 {
                "Silencio (1 vta)".to_string()
            } else {
                format!("Silencio ({rem} vtas)")
            }
        })
    }

    pub fn reset_for_new_session(&mut self) {
        self.silence_until_lap = None;
        self.silence_indefinite = false;
        self.last_topic = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_bounded_turns_repeat_and_lap_silence_expiry() {
        let mut mem = ConversationMemory::default();
        for i in 0..8 {
            mem.record_driver_turn(&format!("msg {i}"), IntentType::FuelRemaining);
        }
        assert_eq!(mem.recent_turns().len(), MAX_MEMORY_TURNS);

        mem.record_engineer_reply("Llevas 30.0 L.", IntentType::FuelRemaining);
        assert_eq!(mem.last_engineer_reply(), Some("Llevas 30.0 L."));
        assert_eq!(mem.last_topic(), Some(ConversationTopic::Fuel));

        // Repeat must not overwrite last_engineer_reply
        mem.record_engineer_reply("Repito: Llevas 30.0 L.", IntentType::RepeatLastMessage);
        assert_eq!(mem.last_engineer_reply(), Some("Llevas 30.0 L."));

        // Silence for 2 laps starting at completed_laps = 5 -> active on 5 and 6, ends on 7
        mem.activate_silence(5, Some(2));
        assert!(mem.is_silenced(5));
        assert_eq!(mem.silence_status_label(5).as_deref(), Some("Silencio (2 vtas)"));
        assert!(!mem.on_lap_completed(6));
        assert!(mem.is_silenced(6));
        assert!(mem.on_lap_completed(7));
        assert!(!mem.is_silenced(7));
    }
}
