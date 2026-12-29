//! Pit stop state machine requiring explicit pilot confirmation before execution.

use uuid::Uuid;

use crate::core::errors::DomainError;
use crate::core::models::{
    now_ms, FuelStrategySnapshot, PitExecutionMode, PitExecutionResult, PitStopPlan,
    PitStopRequest, PitStopStatus, TelemetryFrame, TyreCompoundInfo,
};
use crate::simulators::assetto_corsa::pitstop_executor::{
    AcQuickPitsExecutor, PitExecutionContext, AC1_PITSTOP_LIMITATION_NOTE, AC1_QUICK_PITS_NOTE,
};
use crate::simulators::base::PitStopExecutor;

use super::validator::{validate_pit_request, validate_pit_request_with_entries};

fn build_confirmation_prompt(plan: &PitStopPlan) -> String {
    let mut parts = Vec::new();
    if plan.change_tyres {
        if let Some(ref c) = plan.compound {
            parts.push(format!("compuesto {c}"));
        } else {
            parts.push("cambio de neumáticos".to_string());
        }
    } else {
        parts.push("sin cambio de neumáticos".to_string());
    }

    if plan.refuel {
        parts.push(format!("{:.1} litros de combustible", plan.fuel_to_add_liters));
    } else {
        parts.push("sin repostaje".to_string());
    }

    let lap_text = plan
        .target_lap
        .map_or_else(|| "en la próxima vuelta".to_string(), |l| format!("en la vuelta {l}"));
    format!("Parada lista {lap_text}: {}. ¿Confirmas?", parts.join(", "))
}

fn build_preview_checklist(
    change_tyres: bool,
    compound: Option<&str>,
    refuel: bool,
    fuel_liters: f32,
    repair_bodywork: bool,
    target_lap: Option<i32>,
) -> Vec<String> {
    let lap_label = target_lap.map_or_else(|| "próxima vuelta".to_string(), |l| format!("vuelta {l}"));
    let mut items = vec![format!("Objetivo: entrar a boxes en {lap_label}.")];
    if change_tyres {
        items.push(format!(
            "Neumáticos: {}.",
            compound.unwrap_or("por confirmar")
        ));
    } else {
        items.push("Neumáticos: mantener juego actual.".to_string());
    }
    if refuel {
        items.push(format!("Combustible: añadir {fuel_liters:.1} L."));
    } else {
        items.push("Combustible: 0.0 L.".to_string());
    }
    if repair_bodywork {
        items.push("Reparación de daños activada.".to_string());
    }
    items
}

pub struct PitStopCoordinator {
    executor: Box<dyn PitStopExecutor>,
    current_plan: PitStopPlan,
}

impl PitStopCoordinator {
    pub fn new(executor: Box<dyn PitStopExecutor>) -> Self {
        Self {
            executor,
            current_plan: PitStopPlan::default(),
        }
    }

    pub fn current_plan(&self) -> PitStopPlan {
        self.current_plan.clone()
    }

    pub fn prepare_plan(
        &mut self,
        request: &PitStopRequest,
        frame: Option<&TelemetryFrame>,
        strategy: &FuelStrategySnapshot,
        available_compounds: &[String],
    ) -> Result<PitStopPlan, DomainError> {
        let validated = validate_pit_request(
            request,
            frame,
            strategy.recommended_fuel_to_add_liters,
            strategy.recommended_pit_lap,
            available_compounds,
        )?;

        let execution_mode = self.executor.mode();
        let execution_note = self.executor.note().to_string();

        self.finalize_prepared_plan(request, validated, execution_mode, execution_note)
    }

    pub fn prepare_plan_with_entries(
        &mut self,
        request: &PitStopRequest,
        frame: Option<&TelemetryFrame>,
        strategy: &FuelStrategySnapshot,
        available_entries: &[TyreCompoundInfo],
        pitstop_auto_apply: bool,
    ) -> Result<PitStopPlan, DomainError> {
        let validated = validate_pit_request_with_entries(
            request,
            frame,
            strategy.recommended_fuel_to_add_liters,
            strategy.recommended_pit_lap,
            available_entries,
        )?;

        let (execution_mode, execution_note) = if pitstop_auto_apply {
            (
                PitExecutionMode::QuickPitsExperimental,
                AC1_QUICK_PITS_NOTE.to_string(),
            )
        } else {
            (
                PitExecutionMode::AssistedSafe,
                AC1_PITSTOP_LIMITATION_NOTE.to_string(),
            )
        };

        self.finalize_prepared_plan(request, validated, execution_mode, execution_note)
    }

    fn finalize_prepared_plan(
        &mut self,
        request: &PitStopRequest,
        validated: super::validator::ValidatedPitParameters,
        execution_mode: PitExecutionMode,
        execution_note: String,
    ) -> Result<PitStopPlan, DomainError> {
        let checklist = build_preview_checklist(
            request.change_tyres,
            validated.compound.as_deref(),
            request.refuel,
            validated.fuel_to_add_liters,
            request.repair_bodywork,
            validated.target_lap,
        );

        let mut plan = PitStopPlan {
            plan_id: Some(Uuid::new_v4().to_string()[..8].to_string()),
            status: PitStopStatus::AwaitingConfirmation,
            execution_mode,
            compound: validated.compound,
            compound_index: validated.compound_index,
            is_compound_verified: validated.is_compound_verified,
            fuel_to_add_liters: validated.fuel_to_add_liters,
            projected_fuel_after_stop_liters: validated.projected_fuel_after_stop_liters,
            change_tyres: request.change_tyres,
            refuel: request.refuel,
            repair_bodywork: request.repair_bodywork,
            target_lap: validated.target_lap,
            checklist,
            warnings: validated.warnings,
            confirmation_prompt: None,
            execution_note: Some(execution_note),
            updated_at_ms: now_ms(),
        };
        plan.confirmation_prompt = Some(build_confirmation_prompt(&plan));
        self.current_plan = plan.clone();
        Ok(plan)
    }

    pub fn begin_confirm(&self) -> Result<PitStopPlan, DomainError> {
        if self.current_plan.status != PitStopStatus::AwaitingConfirmation {
            return Err(DomainError::InvalidStateTransition(
                "No hay ninguna parada pendiente de confirmación.".to_string(),
            ));
        }
        Ok(self.current_plan.clone())
    }

    pub fn finish_confirm(&mut self, result: PitExecutionResult) -> (PitStopPlan, PitExecutionResult) {
        self.current_plan.status = PitStopStatus::Confirmed;
        self.current_plan.execution_mode = result.mode;
        if !result.checklist.is_empty() {
            self.current_plan.checklist = result.checklist.clone();
        }
        self.current_plan.execution_note = Some(result.message.clone());
        self.current_plan.confirmation_prompt = None;
        self.current_plan.updated_at_ms = now_ms();
        (self.current_plan.clone(), result)
    }

    pub fn confirm_plan(&mut self) -> Result<(PitStopPlan, PitExecutionResult), DomainError> {
        let pending = self.begin_confirm()?;
        let result = self.executor.execute_confirmed_plan(&pending);
        Ok(self.finish_confirm(result))
    }

    pub fn confirm_plan_with_executor(
        &mut self,
        quick_pits: &AcQuickPitsExecutor,
        ctx: &PitExecutionContext,
    ) -> Result<(PitStopPlan, PitExecutionResult), DomainError> {
        let pending = self.begin_confirm()?;
        let result = quick_pits.execute_with_context(&pending, ctx);
        Ok(self.finish_confirm(result))
    }

    pub fn cancel_plan(&mut self) -> PitStopPlan {
        if self.current_plan.status == PitStopStatus::Idle {
            return self.current_plan.clone();
        }
        self.current_plan.status = PitStopStatus::Cancelled;
        self.current_plan.confirmation_prompt = None;
        self.current_plan.execution_note = Some("Parada cancelada por el piloto.".to_string());
        self.current_plan.updated_at_ms = now_ms();
        self.current_plan.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::models::{
        EnvironmentTelemetry, RaceFlag, SessionType, SimStatus, SourceMode, TyreTelemetry,
    };
    use crate::simulators::assetto_corsa::pitstop_executor::AssistedPitStopExecutor;

    fn frame(fuel: f32, max_fuel: f32, completed: i32) -> TelemetryFrame {
        TelemetryFrame {
            timestamp_ms: 1,
            packet_id: 1,
            source_mode: SourceMode::Live,
            simulator_name: "AC1".into(),
            sim_status: SimStatus::Live,
            session_type: SessionType::Race,
            car_model: "gt3".into(),
            track_name: "imola".into(),
            track_config: String::new(),
            driver_name: String::new(),
            speed_kmh: 180.0,
            rpms: 6800,
            max_rpm: 8500,
            gear: 3,
            gas: 1.0,
            brake: 0.0,
            fuel_liters: fuel,
            max_fuel_liters: max_fuel,
            completed_laps: completed,
            total_laps: 20,
            is_timed_race: false,
            has_extra_lap: false,
            session_time_left_s: 0.0,
            position: 3,
            current_lap_ms: 0,
            last_lap_ms: 0,
            best_lap_ms: 0,
            normalized_spline_pos: 0.0,
            is_in_pit: false,
            is_in_pit_lane: false,
            pit_window_start: 0,
            pit_window_end: 0,
            mandatory_pit_done: false,
            flag: RaceFlag::None,
            tyres: TyreTelemetry::default(),
            environment: EnvironmentTelemetry::default(),
            steer_angle: 0.0,
            acc_g_lat: 0.0,
            acc_g_lon: 0.0,
            wheel_slip: crate::core::models::WheelQuad::default(),
            car_pos_x: 0.0,
            car_pos_y: 0.0,
            car_pos_z: 0.0,
            track_length_m: 4900.0,
        }
    }

    #[test]
    fn caps_fuel_to_tank_and_requires_confirmation() {
        let mut coord = PitStopCoordinator::new(Box::new(AssistedPitStopExecutor));
        let req = PitStopRequest {
            compound: Some("Medium".into()),
            fuel_to_add_liters: Some(40.0),
            change_tyres: true,
            refuel: true,
            target_lap: None,
            repair_bodywork: false,
            origin: "UI".into(),
        };
        let f = frame(75.0, 100.0, 8);
        let plan = coord
            .prepare_plan(
                &req,
                Some(&f),
                &FuelStrategySnapshot::default(),
                &["Soft".into(), "Medium".into(), "Hard".into()],
            )
            .unwrap();
        assert_eq!(plan.status, PitStopStatus::AwaitingConfirmation);
        assert_eq!(plan.fuel_to_add_liters, 25.0);
        assert!(plan.is_compound_verified);
        assert!(plan.warnings.iter().any(|w| w.contains("limitó")));

        let (confirmed, result) = coord.confirm_plan().unwrap();
        assert_eq!(confirmed.status, PitStopStatus::Confirmed);
        assert!(result.succeeded);
    }

    #[test]
    fn rejects_confirm_without_pending_plan_and_past_lap() {
        let mut coord = PitStopCoordinator::new(Box::new(AssistedPitStopExecutor));
        assert!(coord.confirm_plan().is_err());

        let req = PitStopRequest {
            compound: Some("Soft".into()),
            fuel_to_add_liters: Some(10.0),
            change_tyres: true,
            refuel: true,
            target_lap: Some(2),
            repair_bodywork: false,
            origin: "UI".into(),
        };
        let f = frame(20.0, 100.0, 5);
        assert!(coord
            .prepare_plan(&req, Some(&f), &FuelStrategySnapshot::default(), &[])
            .is_err());
    }

    #[test]
    fn prepare_plan_with_entries_tracks_compound_index_and_auto_apply_mode() {
        let mut coord = PitStopCoordinator::new(Box::new(AssistedPitStopExecutor));
        let entries = vec![
            TyreCompoundInfo {
                index: 0,
                name: "Slick Soft".into(),
                short_name: "S".into(),
            },
            TyreCompoundInfo {
                index: 1,
                name: "Slick Medium".into(),
                short_name: "M".into(),
            },
        ];
        let req = PitStopRequest {
            compound: Some("M".into()),
            fuel_to_add_liters: Some(20.0),
            change_tyres: true,
            refuel: true,
            target_lap: Some(9),
            repair_bodywork: false,
            origin: "UI".into(),
        };
        let f = frame(30.0, 100.0, 8);

        let auto_plan = coord
            .prepare_plan_with_entries(&req, Some(&f), &FuelStrategySnapshot::default(), &entries, true)
            .unwrap();
        assert_eq!(auto_plan.execution_mode, PitExecutionMode::QuickPitsExperimental);
        assert_eq!(auto_plan.compound.as_deref(), Some("Slick Medium"));
        assert_eq!(auto_plan.compound_index, Some(1));
        assert!(auto_plan.is_compound_verified);
        assert!(!auto_plan
            .execution_note
            .as_deref()
            .unwrap_or("")
            .contains("Modo Asistido Seguro"));

        let safe_plan = coord
            .prepare_plan_with_entries(&req, Some(&f), &FuelStrategySnapshot::default(), &entries, false)
            .unwrap();
        assert_eq!(safe_plan.execution_mode, PitExecutionMode::AssistedSafe);
        assert_eq!(safe_plan.compound_index, Some(1));
    }
}
