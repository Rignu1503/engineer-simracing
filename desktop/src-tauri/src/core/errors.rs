//! Typed domain error hierarchy for FDA Race Engineer.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum DomainError {
    #[error("{0}")]
    SimulatorConnection(String),

    #[error("{0}")]
    PitStopValidation(String),

    #[error("{0}")]
    InvalidStateTransition(String),

    #[error("{0}")]
    Configuration(String),

    #[error("{0}")]
    Storage(String),

    #[error("{0}")]
    VoiceProcessing(String),
}
