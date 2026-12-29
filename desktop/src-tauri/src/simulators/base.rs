//! Abstract simulator ports keeping core race engineering logic decoupled from any sim.

use crate::core::models::{
    PitExecutionMode, PitExecutionResult, PitStopPlan, SimulatorCapabilitiesSnapshot, SourceMode,
    TelemetryFrame,
};

pub trait SimulatorAdapter: Send {
    fn name(&self) -> &'static str;
    fn source_mode(&self) -> SourceMode;
    fn capabilities(&self) -> SimulatorCapabilitiesSnapshot;
    fn connect(&mut self) -> bool;
    fn disconnect(&mut self);
    fn is_connected(&self) -> bool;
    fn read_frame(&mut self) -> Option<TelemetryFrame>;
}

pub trait PitStopExecutor: Send + Sync {
    fn mode(&self) -> PitExecutionMode;
    fn note(&self) -> &'static str;
    fn execute_confirmed_plan(&self, plan: &PitStopPlan) -> PitExecutionResult;
}
