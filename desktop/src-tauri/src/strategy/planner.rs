//! Deterministic multi-stop race strategy comparison planner (baseline fuel-only fallback).

use crate::core::models::StrategyOption;

fn round_1(value: f32) -> f32 {
    (value * 10.0).round() / 10.0
}

fn split_pit_laps(current_lap: i32, total_remaining_laps: f32, stops: usize) -> Vec<i32> {
    if stops == 0 {
        return Vec::new();
    }
    let stint_length = (total_remaining_laps / (stops as f32 + 1.0)).max(1.0);
    (1..=stops)
        .map(|idx| current_lap + (stint_length * idx as f32).round().max(1.0) as i32)
        .collect()
}

pub struct PlannerInput {
    pub current_lap: i32,
    pub remaining_laps: f32,
    pub fuel_current_liters: f32,
    pub max_fuel_liters: f32,
    pub burn_per_lap_liters: f32,
    pub safety_margin_laps: f32,
    pub pit_window_start: Option<i32>,
    pub pit_window_end: Option<i32>,
}

pub fn build_strategy_options(input: &PlannerInput) -> Vec<StrategyOption> {
    let total_fuel_needed =
        (input.remaining_laps + input.safety_margin_laps) * input.burn_per_lap_liters;
    let deficit = (total_fuel_needed - input.fuel_current_liters).max(0.0);
    let safe_tank = input.max_fuel_liters.max(1.0);

    let mandatory_window = matches!(
        (input.pit_window_start, input.pit_window_end),
        (Some(_), Some(end)) if end > 0
    );
    let zero_feasible = deficit <= 0.01 && !mandatory_window;
    let zero_rationale = if zero_feasible {
        "Alcanza para terminar sin parar manteniendo el margen.".to_string()
    } else if mandatory_window && deficit <= 0.01 {
        "Hay ventana de parada obligatoria en esta sesión.".to_string()
    } else {
        format!("Faltan {deficit:.1} L para completar la carrera sin parar.")
    };

    let mut options = vec![StrategyOption {
        stops: 0,
        label: "Sin parada (0 stops)".to_string(),
        is_feasible: zero_feasible,
        pit_laps: Vec::new(),
        fuel_to_add_per_stop_liters: Vec::new(),
        total_fuel_needed_liters: round_1(total_fuel_needed),
        rationale: zero_rationale,
        plan_id: Some("fuel_0stop".to_string()),
        compounds_sequence: Vec::new(),
        estimated_total_time_ms: None,
        delta_vs_best_ms: None,
        starting_fuel_liters: None,
    }];

    // 1 stop
    let safe_laps_now = ((input.fuel_current_liters / input.burn_per_lap_liters)
        - input.safety_margin_laps)
        .max(0.0);
    let mut one_stop_lap = input.current_lap + (safe_laps_now.floor() as i32).max(1);
    if let (Some(ws), Some(we)) = (input.pit_window_start, input.pit_window_end) {
        if we >= ws {
            one_stop_lap = one_stop_lap.clamp(ws, we);
        }
    }
    let max_pit_lap = input.current_lap + ((input.remaining_laps.ceil() as i32) - 1).max(1);
    one_stop_lap = one_stop_lap.min(max_pit_lap);

    let laps_to_pit = (one_stop_lap - input.current_lap).max(0) as f32;
    let fuel_at_pit =
        (input.fuel_current_liters - laps_to_pit * input.burn_per_lap_liters).max(0.0);
    let one_stop_feasible = (fuel_at_pit + deficit) <= safe_tank + 0.01 && safe_laps_now >= 0.5;
    let one_stop_add = round_1(deficit);
    let one_stop_rationale = if one_stop_feasible {
        format!("Parada recomendada en vuelta {one_stop_lap} añadiendo {one_stop_add:.1} L.")
    } else if safe_laps_now < 0.5 {
        "El combustible actual no alcanza con margen para llegar a una parada segura.".to_string()
    } else {
        format!("El tanque máximo ({safe_tank:.0} L) no alcanza para terminar en una sola parada.")
    };

    options.push(StrategyOption {
        stops: 1,
        label: "1 parada".to_string(),
        is_feasible: one_stop_feasible,
        pit_laps: vec![one_stop_lap],
        fuel_to_add_per_stop_liters: vec![one_stop_add],
        total_fuel_needed_liters: round_1(total_fuel_needed),
        rationale: one_stop_rationale,
        plan_id: Some("fuel_1stop".to_string()),
        compounds_sequence: Vec::new(),
        estimated_total_time_ms: None,
        delta_vs_best_ms: None,
        starting_fuel_liters: None,
    });

    // 2 stops
    if input.remaining_laps >= 6.0 {
        let two_laps = split_pit_laps(input.current_lap, input.remaining_laps, 2);
        let per_stop = round_1(deficit / 2.0);
        let two_feasible = per_stop <= safe_tank;
        let two_rationale = if deficit > 0.1 {
            format!(
                "Stints más cortos y ligeros: boxes en vueltas {} y {} (~{per_stop:.1} L por parada).",
                two_laps[0], two_laps[1]
            )
        } else {
            format!(
                "Permite dos juegos frescos de neumáticos: vueltas {} y {}.",
                two_laps[0], two_laps[1]
            )
        };
        options.push(StrategyOption {
            stops: 2,
            label: "2 paradas".to_string(),
            is_feasible: two_feasible,
            pit_laps: two_laps,
            fuel_to_add_per_stop_liters: vec![per_stop, per_stop],
            total_fuel_needed_liters: round_1(total_fuel_needed),
            rationale: two_rationale,
            plan_id: Some("fuel_2stop".to_string()),
            compounds_sequence: Vec::new(),
            estimated_total_time_ms: None,
            delta_vs_best_ms: None,
            starting_fuel_liters: None,
        });
    }

    options
}
