//! Deterministic multivariable race strategy optimizer minimizing Total Race Time.
//! Evaluates 0, 1, 2, and 3-stop compound sequences, pit-lane transit + service loss,
//! fuel-mass lap penalty, tyre cliff thresholds, optimal starting fuel, and FDA rules.

use std::collections::BTreeSet;

use crate::core::models::{
    CompoundStintProfile, OptimizedStrategyPlan, ProjectedLapPoint, RaceLengthMode,
    RaceRulesConfig, StintPlan, FUEL_DENSITY_KG_PER_LITER,
};

#[derive(Debug, Clone)]
pub struct LiveRacePosition<'a> {
    pub current_lap: i32,
    pub remaining_laps_override: Option<f32>,
    pub current_fuel_liters: f32,
    pub current_compound: &'a str,
    pub current_stint_laps_done: i32,
    pub current_min_wear_pct: Option<f32>,
    pub mandatory_pit_done: bool,
}

pub struct OptimizerInput<'a> {
    pub rules: &'a RaceRulesConfig,
    pub pit_transit_loss_s: f32,
    pub max_fuel_liters: f32,
    pub compound_profiles: &'a [CompoundStintProfile],
    pub fallback_burn_l_per_lap: Option<f32>,
    pub fallback_lap_time_ms: Option<i32>,
    pub pinned_plan_id: Option<&'a str>,
    pub live_state: Option<LiveRacePosition<'a>>,
}

struct EvaluatedCandidate {
    plan: OptimizedStrategyPlan,
}

fn round_1(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

pub fn resolve_total_race_laps(
    rules: &RaceRulesConfig,
    compound_profiles: &[CompoundStintProfile],
    fallback_lap_time_ms: Option<i32>,
) -> i32 {
    match rules.mode {
        RaceLengthMode::Laps => rules.total_laps.clamp(1, 250),
        RaceLengthMode::TimedMinutes => {
            let best_base_ms = compound_profiles
                .iter()
                .filter_map(|p| p.base_lap_time_ms)
                .fold(None::<f64>, |acc, v| Some(acc.map_or(v, |a| a.min(v))))
                .or_else(|| fallback_lap_time_ms.filter(|&v| v > 15_000).map(f64::from))
                .unwrap_or(95_000.0);
            let leader_lap_s =
                ((best_base_ms / 1000.0) - rules.leader_pace_offset_s as f64).max(20.0);
            let total_s = (rules.duration_minutes.max(1.0) * 60.0) as f64;
            let mut laps = (total_s / leader_lap_s).ceil() as i32;
            if rules.has_extra_lap {
                laps += 1;
            }
            laps.clamp(1, 250)
        }
    }
}

pub fn optimize_race_strategies(input: &OptimizerInput<'_>) -> Vec<OptimizedStrategyPlan> {
    let usable_profiles: Vec<&CompoundStintProfile> = input
        .compound_profiles
        .iter()
        .filter(|p| p.base_lap_time_ms.is_some())
        .collect();

    let safe_tank = input
        .rules
        .max_fuel_override_liters
        .filter(|&v| v > 5.0)
        .unwrap_or(input.max_fuel_liters)
        .max(10.0);

    let total_race_laps = resolve_total_race_laps(
        input.rules,
        input.compound_profiles,
        input.fallback_lap_time_ms,
    );

    let (start_lap_num, remaining_laps) = if let Some(ref live) = input.live_state {
        let rem = live
            .remaining_laps_override
            .map(|r| r.ceil() as i32)
            .unwrap_or_else(|| (total_race_laps - live.current_lap).max(0));
        (live.current_lap + 1, rem.max(1))
    } else {
        (1, total_race_laps.max(1))
    };

    if usable_profiles.is_empty() {
        return build_fuel_only_fallback_plans(input, start_lap_num, remaining_laps, safe_tank);
    }

    let max_stops: u8 = if remaining_laps >= 24 {
        3
    } else if remaining_laps >= 6 {
        2
    } else {
        1
    };

    let mut candidates: Vec<EvaluatedCandidate> = Vec::new();
    for stops in 0..=max_stops {
        let sequences = generate_compound_sequences(&usable_profiles, stops, input.live_state.as_ref());
        for seq in sequences {
            if let Some(best_for_seq) = evaluate_best_split_for_sequence(
                &seq,
                stops,
                start_lap_num,
                remaining_laps,
                safe_tank,
                input,
            ) {
                candidates.push(best_for_seq);
            }
        }
    }

    // Sort feasible plans ascending by estimated_total_time_ms, then infeasible plans
    candidates.sort_by(|a, b| {
        match (a.plan.is_feasible, b.plan.is_feasible) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => a
                .plan
                .estimated_total_time_ms
                .unwrap_or(i64::MAX)
                .cmp(&b.plan.estimated_total_time_ms.unwrap_or(i64::MAX)),
        }
    });

    // Deduplicate plans with identical labels keeping the fastest split, cap output cleanly
    let mut final_plans: Vec<OptimizedStrategyPlan> = Vec::new();
    let mut seen_ids = BTreeSet::new();
    let mut infeasible_kept = 0_usize;

    for cand in candidates {
        if !seen_ids.insert(cand.plan.id.clone()) {
            continue;
        }
        if cand.plan.is_feasible {
            if final_plans.iter().filter(|p| p.is_feasible).count() < 5 {
                final_plans.push(cand.plan);
            }
        } else if infeasible_kept < 2 {
            infeasible_kept += 1;
            final_plans.push(cand.plan);
        }
    }

    let best_time = final_plans
        .iter()
        .filter(|p| p.is_feasible)
        .filter_map(|p| p.estimated_total_time_ms)
        .min();

    let mut marked_recommended = false;
    for plan in &mut final_plans {
        if let (Some(best), Some(tot)) = (best_time, plan.estimated_total_time_ms) {
            plan.delta_vs_best_ms = Some(tot - best);
        }
        if plan.is_feasible && !marked_recommended {
            plan.is_recommended = true;
            marked_recommended = true;
        }
        plan.is_pinned = input
            .pinned_plan_id
            .is_some_and(|pid| pid == plan.id.as_str());
    }

    final_plans
}

fn generate_compound_sequences<'a>(
    profiles: &[&'a CompoundStintProfile],
    stops: u8,
    live: Option<&LiveRacePosition<'_>>,
) -> Vec<Vec<&'a CompoundStintProfile>> {
    let stint_count = stops as usize + 1;
    let first_choices: Vec<&'a CompoundStintProfile> = if let Some(l) = live {
        let matched: Vec<_> = profiles
            .iter()
            .copied()
            .filter(|p| p.compound.eq_ignore_ascii_case(l.current_compound))
            .collect();
        if matched.is_empty() {
            vec![profiles[0]]
        } else {
            matched
        }
    } else {
        profiles.to_vec()
    };

    // Cap branching on 3-stop endurance to top 3 fastest compounds to stay < 1 ms
    let pool: Vec<&'a CompoundStintProfile> = if stops >= 3 && profiles.len() > 3 {
        let mut sorted = profiles.to_vec();
        sorted.sort_by(|a, b| {
            a.base_lap_time_ms
                .partial_cmp(&b.base_lap_time_ms)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        sorted.into_iter().take(3).collect()
    } else {
        profiles.to_vec()
    };

    let mut results: Vec<Vec<&'a CompoundStintProfile>> = first_choices
        .into_iter()
        .map(|c| vec![c])
        .collect();

    for _ in 1..stint_count {
        let mut next = Vec::with_capacity(results.len() * pool.len());
        for prefix in &results {
            for &c in &pool {
                let mut extended = prefix.clone();
                extended.push(c);
                next.push(extended);
            }
        }
        results = next;
    }
    results
}

fn evaluate_best_split_for_sequence(
    seq: &[&CompoundStintProfile],
    stops: u8,
    start_lap_num: i32,
    remaining_laps: i32,
    safe_tank: f32,
    input: &OptimizerInput<'_>,
) -> Option<EvaluatedCandidate> {
    if remaining_laps < (stops as i32 + 1) {
        return None;
    }
    let splits = generate_candidate_stint_splits(remaining_laps, stops, start_lap_num, input.rules);
    let mut best_feasible: Option<EvaluatedCandidate> = None;
    let mut best_infeasible: Option<EvaluatedCandidate> = None;

    for stint_lengths in splits {
        let cand = score_single_split(seq, &stint_lengths, start_lap_num, safe_tank, input);
        if cand.plan.is_feasible {
            let is_better = best_feasible.as_ref().is_none_or(|cur| {
                cand.plan.estimated_total_time_ms < cur.plan.estimated_total_time_ms
            });
            if is_better {
                best_feasible = Some(cand);
            }
        } else {
            let is_better = best_infeasible.as_ref().is_none_or(|cur| {
                cand.plan.estimated_total_time_ms < cur.plan.estimated_total_time_ms
            });
            if is_better {
                best_infeasible = Some(cand);
            }
        }
    }

    best_feasible.or(best_infeasible)
}

fn generate_candidate_stint_splits(
    remaining_laps: i32,
    stops: u8,
    start_lap_num: i32,
    rules: &RaceRulesConfig,
) -> Vec<Vec<i32>> {
    if stops == 0 {
        return vec![vec![remaining_laps]];
    }
    if stops == 1 {
        let mut out = Vec::new();
        for s1 in 1..remaining_laps {
            let pit_lap = start_lap_num + s1 - 1;
            if let (Some(ws), Some(we)) = (rules.pit_window_start, rules.pit_window_end) {
                if we >= ws && remaining_laps > 3 && !(ws..=we).contains(&pit_lap) {
                    continue;
                }
            }
            out.push(vec![s1, remaining_laps - s1]);
        }
        if out.is_empty() {
            let half = (remaining_laps / 2).max(1);
            out.push(vec![half, (remaining_laps - half).max(1)]);
        }
        return out;
    }
    if stops == 2 {
        let mut out = Vec::new();
        let step = if remaining_laps > 36 { 2 } else { 1 };
        let mut s1 = 2;
        while s1 <= remaining_laps - 4 {
            let mut s2 = 2;
            while s1 + s2 <= remaining_laps - 2 {
                let s3 = remaining_laps - s1 - s2;
                out.push(vec![s1, s2, s3]);
                s2 += step;
            }
            s1 += step;
        }
        if out.is_empty() {
            let b = (remaining_laps / 3).max(1);
            out.push(vec![b, b, (remaining_laps - 2 * b).max(1)]);
        }
        return out;
    }

    // 3 stops: search balanced & front/back-weighted variations around quarter splits
    let q = (remaining_laps / 4).max(2);
    let mut out = Vec::new();
    for d1 in [-3, -1, 0, 1, 3] {
        for d2 in [-2, 0, 2] {
            for d3 in [-2, 0, 2] {
                let s1 = (q + d1).max(2);
                let s2 = (q + d2).max(2);
                let s3 = (q + d3).max(2);
                let s4 = remaining_laps - s1 - s2 - s3;
                if s4 >= 2 {
                    out.push(vec![s1, s2, s3, s4]);
                }
            }
        }
    }
    if out.is_empty() {
        out.push(vec![q, q, q, (remaining_laps - 3 * q).max(1)]);
    }
    out
}

fn score_single_split(
    seq: &[&CompoundStintProfile],
    stint_lengths: &[i32],
    start_lap_num: i32,
    safe_tank: f32,
    input: &OptimizerInput<'_>,
) -> EvaluatedCandidate {
    let stops = (seq.len().saturating_sub(1)) as u8;
    let rules = input.rules;
    let mut warnings: Vec<String> = Vec::new();
    let mut is_feasible = true;

    let mandatory_remaining = rules.mandatory_pit_stop
        && !input.live_state.as_ref().is_some_and(|l| l.mandatory_pit_done);
    if mandatory_remaining && stops == 0 {
        is_feasible = false;
        warnings.push("Reglamento exige parada obligatoria en boxes.".to_string());
    }

    let distinct_compounds: BTreeSet<String> = seq
        .iter()
        .map(|p| p.compound.to_ascii_lowercase())
        .collect();
    if rules.min_distinct_compounds > 1
        && (distinct_compounds.len() as u8) < rules.min_distinct_compounds
    {
        is_feasible = false;
        warnings.push(format!(
            "Reglamento exige al menos {} compuestos distintos.",
            rules.min_distinct_compounds
        ));
    }

    // Per-stint fuel requirement
    let stint_burns: Vec<f32> = seq
        .iter()
        .map(|p| {
            p.fuel_burn_l_per_lap
                .or(input.fallback_burn_l_per_lap)
                .unwrap_or(2.6)
                .max(0.1)
        })
        .collect();
    let reserve_liters = rules.safety_margin_laps.max(0.0) * stint_burns.last().copied().unwrap_or(2.5);
    let stint_fuel_used: Vec<f32> = stint_lengths
        .iter()
        .zip(stint_burns.iter())
        .map(|(&laps, &burn)| laps as f32 * burn)
        .collect();
    let total_fuel_needed = stint_fuel_used.iter().sum::<f32>() + reserve_liters;

    // Solve starting fuel & per-stop refuel optimally:
    // Carrying only the fuel needed for each stint minimizes lap-time weight penalty!
    let starting_fuel: f32;
    let mut fuel_adds: Vec<f32> = Vec::with_capacity(stops as usize);

    if let Some(ref live) = input.live_state {
        starting_fuel = live.current_fuel_liters.max(0.0);
    } else if stops == 0 {
        starting_fuel = total_fuel_needed;
    } else {
        // Carry exact Stint 1 fuel + small 0.35-lap buffer before pit entry
        let stint1_needed = stint_fuel_used[0] + (0.35 * stint_burns[0]).min(reserve_liters);
        // Check if later stints exceed tank capacity; if so, carry extra from start when tank allows
        starting_fuel = stint1_needed.min(safe_tank);
    }

    let mut running_fuel = starting_fuel;
    let mut stints_out: Vec<StintPlan> = Vec::with_capacity(seq.len());
    let mut projections: Vec<ProjectedLapPoint> = Vec::new();
    let mut pit_laps: Vec<i32> = Vec::with_capacity(stops as usize);
    let mut total_time_ms: f64 = 0.0;
    let mut pit_loss_total_s: f32 = 0.0;

    let fuel_pen_ms_per_liter = (FUEL_DENSITY_KG_PER_LITER
        * rules.fuel_weight_penalty_s_per_kg_lap.max(0.0)
        * 1000.0) as f64;

    let mut lap_cursor = start_lap_num;

    for (idx, (&profile, &laps)) in seq.iter().zip(stint_lengths.iter()).enumerate() {
        let burn = stint_burns[idx];
        let needed_this_stint = stint_fuel_used[idx]
            + if idx + 1 == seq.len() {
                reserve_liters
            } else {
                (0.25 * burn).min(reserve_liters)
            };

        if idx > 0 {
            let add = (needed_this_stint - running_fuel).max(0.0);
            if running_fuel + add > safe_tank + 0.05 {
                is_feasible = false;
                warnings.push(format!(
                    "Stint {} requiere {:.1} L (supera depósito de {:.0} L).",
                    idx + 1,
                    running_fuel + add,
                    safe_tank
                ));
            }
            let clamped_add = add.min((safe_tank - running_fuel).max(0.0));
            fuel_adds.push(round_1(clamped_add));
            running_fuel += clamped_add;

            let refuel_s = clamped_add / rules.refuel_rate_l_per_s.max(0.4);
            let tyre_s = rules.tyre_change_time_s.max(0.0);
            let service_s = if rules.simultaneous_fuel_and_tyres {
                tyre_s.max(refuel_s)
            } else {
                tyre_s + refuel_s
            };
            let stop_loss_s = input.pit_transit_loss_s.max(5.0) + service_s;
            pit_loss_total_s += stop_loss_s;
            total_time_ms += (stop_loss_s * 1000.0) as f64;
        } else if running_fuel + 0.05 < needed_this_stint {
            is_feasible = false;
            warnings.push(format!(
                "Combustible insuficiente en stint 1 ({:.1} L disponibles vs {:.1} L necesarios).",
                running_fuel, needed_this_stint
            ));
        }

        let stint_fuel_start = running_fuel;
        let base_ms = profile.base_lap_time_ms.unwrap_or(95_000.0);
        let deg_ms = profile.pace_deg_ms_per_lap.unwrap_or(0.0);
        let wear_rate = profile.wear_pct_per_lap;

        let (initial_wear, age_offset) = if idx == 0 {
            if let Some(ref live) = input.live_state {
                (
                    live.current_min_wear_pct.unwrap_or(100.0),
                    live.current_stint_laps_done.max(0),
                )
            } else {
                (100.0_f32, 0_i32)
            }
        } else {
            (100.0_f32, 0_i32)
        };

        let mut stint_time_ms = 0.0_f64;
        let mut current_wear = initial_wear;

        for local_lap in 0..laps {
            let lap_num = lap_cursor + local_lap;
            let tyre_age = age_offset + local_lap;
            let cliff_extra_ms = if let Some(cliff) = profile.cliff_lap {
                if tyre_age + 1 > cliff {
                    ((tyre_age + 1 - cliff) as f64).powi(2) * 380.0
                } else {
                    0.0
                }
            } else {
                0.0
            };

            let lap_ms = base_ms
                + (tyre_age as f64 * deg_ms)
                + cliff_extra_ms
                + (running_fuel.max(0.0) as f64 * fuel_pen_ms_per_liter);

            stint_time_ms += lap_ms;
            running_fuel = (running_fuel - burn).max(0.0);
            if let Some(w) = wear_rate {
                current_wear = (current_wear - w).max(0.0);
            }

            let is_pit_at_end = idx + 1 < seq.len() && local_lap + 1 == laps;
            projections.push(ProjectedLapPoint {
                lap: lap_num,
                compound: profile.compound.clone(),
                projected_lap_ms: lap_ms.round() as i32,
                projected_wear_pct: wear_rate.map(|_| round_1(current_wear)),
                is_pit_lap: is_pit_at_end,
            });
        }

        if wear_rate.is_some() && current_wear < rules.min_safe_tyre_life_pct {
            if current_wear < 8.0 {
                is_feasible = false;
            }
            warnings.push(format!(
                "Stint {} ({}) baja a {:.0}% de goma (umbral seguro {:.0}%).",
                idx + 1,
                profile.compound,
                current_wear,
                rules.min_safe_tyre_life_pct
            ));
        }

        let end_lap = lap_cursor + laps - 1;
        if idx + 1 < seq.len() {
            pit_laps.push(end_lap);
            if let (Some(ws), Some(we)) = (rules.pit_window_start, rules.pit_window_end) {
                if we >= ws && stops == 1 && !(ws..=we).contains(&end_lap) {
                    is_feasible = false;
                    warnings.push(format!(
                        "Parada V{end_lap} fuera de ventana obligatoria (V{ws}–V{we})."
                    ));
                }
            }
        }

        stints_out.push(StintPlan {
            stint_index: (idx + 1) as u8,
            compound: profile.compound.clone(),
            start_lap: lap_cursor,
            end_lap,
            laps,
            fuel_start_liters: round_1(stint_fuel_start),
            fuel_end_liters: round_1(running_fuel),
            projected_end_wear_pct: wear_rate.map(|_| round_1(current_wear)),
            projected_stint_time_ms: stint_time_ms.round() as i64,
        });

        total_time_ms += stint_time_ms;
        lap_cursor += laps;
    }

    let compounds_sequence: Vec<String> = seq.iter().map(|p| p.compound.clone()).collect();
    let seq_str = compounds_sequence.join(" → ");
    let id = format!(
        "stops{}_{}",
        stops,
        compounds_sequence
            .iter()
            .map(|c| c.to_ascii_lowercase().replace(' ', "_"))
            .collect::<Vec<_>>()
            .join("_")
    );
    let stop_word = match stops {
        0 => "Sin parada".to_string(),
        1 => "1 parada".to_string(),
        n => format!("{n} paradas"),
    };
    let label = format!("{stop_word} · {seq_str}");

    let rationale = if !is_feasible {
        warnings
            .first()
            .cloned()
            .unwrap_or_else(|| "No cumple restricciones de carrera.".to_string())
    } else if stops == 0 {
        format!(
            "Salida con {:.1} L en {} sin pérdida de pit lane.",
            round_1(starting_fuel),
            seq_str
        )
    } else {
        let pits_fmt = pit_laps
            .iter()
            .map(|l| format!("V{l}"))
            .collect::<Vec<_>>()
            .join(", ");
        let adds_fmt = fuel_adds
            .iter()
            .map(|f| format!("+{f:.1} L"))
            .collect::<Vec<_>>()
            .join(" / ");
        format!(
            "Salida {:.1} L · Box en {pits_fmt} ({adds_fmt}) · Pit total {:.1} s.",
            round_1(starting_fuel),
            pit_loss_total_s
        )
    };

    EvaluatedCandidate {
        plan: OptimizedStrategyPlan {
            id,
            label,
            stops,
            compounds_sequence,
            is_feasible,
            is_recommended: false,
            is_pinned: false,
            estimated_total_time_ms: Some(total_time_ms.round() as i64),
            delta_vs_best_ms: None,
            starting_fuel_liters: round_1(starting_fuel),
            total_fuel_needed_liters: round_1(total_fuel_needed),
            pit_laps,
            fuel_to_add_per_stop_liters: fuel_adds,
            pit_time_loss_total_s: round_1(pit_loss_total_s),
            stints: stints_out,
            lap_projections: projections,
            warnings,
            rationale,
        },
    }
}

fn build_fuel_only_fallback_plans(
    input: &OptimizerInput<'_>,
    start_lap_num: i32,
    remaining_laps: i32,
    safe_tank: f32,
) -> Vec<OptimizedStrategyPlan> {
    let Some(burn) = input.fallback_burn_l_per_lap.filter(|&v| v > 0.05) else {
        return Vec::new();
    };
    let synthetic_compound = input
        .live_state
        .as_ref()
        .map(|l| l.current_compound)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Actual");

    let synthetic = CompoundStintProfile {
        compound: synthetic_compound.to_string(),
        quality: crate::core::models::DataQuality::ManualProfile,
        sample_laps: 0,
        live_sample_laps: 0,
        base_lap_time_ms: input.fallback_lap_time_ms.filter(|&v| v > 15_000).map(f64::from),
        pace_deg_ms_per_lap: Some(0.0),
        wear_pct_per_lap: None,
        limiting_wheel: None,
        fuel_burn_l_per_lap: Some(burn),
        estimated_max_stint_laps: None,
        cliff_lap: None,
        notes: "Sólo consumo verificado (sin historial de degradación por compuesto).".to_string(),
    };

    if synthetic.base_lap_time_ms.is_some() {
        let profiles = [synthetic];
        let mut cloned_input = OptimizerInput {
            rules: input.rules,
            pit_transit_loss_s: input.pit_transit_loss_s,
            max_fuel_liters: input.max_fuel_liters,
            compound_profiles: &profiles,
            fallback_burn_l_per_lap: Some(burn),
            fallback_lap_time_ms: input.fallback_lap_time_ms,
            pinned_plan_id: input.pinned_plan_id,
            live_state: input.live_state.clone(),
        };
        if cloned_input.rules.min_distinct_compounds > 1 {
            // Cannot verify multi-compound without compound profiles; note warning cleanly
            let mut relaxed = input.rules.clone();
            relaxed.min_distinct_compounds = 1;
            cloned_input.rules = &relaxed;
            return optimize_race_strategies(&cloned_input);
        }
        return optimize_race_strategies(&cloned_input);
    }

    // Pure fuel fallback when neither lap time nor compound profiles exist yet
    let total_needed = (remaining_laps as f32 + input.rules.safety_margin_laps.max(0.0)) * burn;
    let start_fuel = input
        .live_state
        .as_ref()
        .map(|l| l.current_fuel_liters)
        .unwrap_or_else(|| total_needed.min(safe_tank));
    let deficit = (total_needed - start_fuel).max(0.0);
    let mid_lap = start_lap_num + (remaining_laps / 2).max(1) - 1;
    let one_feasible = deficit <= safe_tank;

    vec![OptimizedStrategyPlan {
        id: "fuel_only_1stop".to_string(),
        label: format!("1 parada · {synthetic_compound}"),
        stops: 1,
        compounds_sequence: vec![synthetic_compound.to_string(), synthetic_compound.to_string()],
        is_feasible: one_feasible,
        is_recommended: one_feasible,
        is_pinned: false,
        estimated_total_time_ms: None,
        delta_vs_best_ms: None,
        starting_fuel_liters: round_1(start_fuel),
        total_fuel_needed_liters: round_1(total_needed),
        pit_laps: vec![mid_lap],
        fuel_to_add_per_stop_liters: vec![round_1(deficit)],
        pit_time_loss_total_s: input.pit_transit_loss_s,
        stints: Vec::new(),
        lap_projections: Vec::new(),
        warnings: vec!["Faltan vueltas limpias para proyectar tiempo total por compuesto.".into()],
        rationale: format!("Parada estimada en V{mid_lap} (+{deficit:.1} L)."),
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::models::DataQuality;

    fn sample_profiles() -> Vec<CompoundStintProfile> {
        vec![
            CompoundStintProfile {
                compound: "Soft".into(),
                quality: DataQuality::Derived,
                sample_laps: 8,
                live_sample_laps: 0,
                base_lap_time_ms: Some(89_200.0),
                pace_deg_ms_per_lap: Some(210.0),
                wear_pct_per_lap: Some(4.2),
                limiting_wheel: Some("FL".into()),
                fuel_burn_l_per_lap: Some(2.6),
                estimated_max_stint_laps: Some(18),
                cliff_lap: Some(17),
                notes: String::new(),
            },
            CompoundStintProfile {
                compound: "Medium".into(),
                quality: DataQuality::Derived,
                sample_laps: 10,
                live_sample_laps: 0,
                base_lap_time_ms: Some(90_000.0),
                pace_deg_ms_per_lap: Some(85.0),
                wear_pct_per_lap: Some(2.4),
                limiting_wheel: Some("FL".into()),
                fuel_burn_l_per_lap: Some(2.6),
                estimated_max_stint_laps: Some(33),
                cliff_lap: Some(34),
                notes: String::new(),
            },
        ]
    }

    #[test]
    fn enforces_fda_mandatory_pit_two_compounds_and_optimizes_starting_fuel() {
        let profiles = sample_profiles();
        let mut rules = RaceRulesConfig::fda_feature_mandatory_pit_default();
        rules.total_laps = 24;
        rules.pit_window_start = Some(8);
        rules.pit_window_end = Some(17);
        rules.min_distinct_compounds = 2;

        let plans = optimize_race_strategies(&OptimizerInput {
            rules: &rules,
            pit_transit_loss_s: 20.0,
            max_fuel_liters: 100.0,
            compound_profiles: &profiles,
            fallback_burn_l_per_lap: Some(2.6),
            fallback_lap_time_ms: Some(90_000),
            pinned_plan_id: None,
            live_state: None,
        });

        assert!(!plans.is_empty());
        let best = &plans[0];
        assert!(best.is_feasible);
        assert!(best.is_recommended);
        assert_eq!(best.delta_vs_best_ms, Some(0));
        assert!(best.stops >= 1);
        // Must use both Soft and Medium (2 distinct compounds)
        let uniq: BTreeSet<_> = best.compounds_sequence.iter().collect();
        assert_eq!(uniq.len(), 2);
        // Must NOT start with full 65L race fuel when pitting in lap ~9-12 (saves weight penalty!)
        assert!(best.starting_fuel_liters < best.total_fuel_needed_liters - 15.0);
        // Pit lap must respect window V8..=V17
        assert!((8..=17).contains(&best.pit_laps[0]));
    }

    #[test]
    fn prefers_one_stop_over_zero_stop_when_soft_cliff_costs_more_than_pit_loss() {
        let mut profiles = sample_profiles();
        profiles.truncate(1); // Only Soft available; cliff at lap 17!
        let mut rules = RaceRulesConfig::fda_sprint_default();
        rules.total_laps = 26;
        rules.mandatory_pit_stop = false;
        rules.min_distinct_compounds = 1;

        let plans = optimize_race_strategies(&OptimizerInput {
            rules: &rules,
            pit_transit_loss_s: 16.0,
            max_fuel_liters: 100.0,
            compound_profiles: &profiles,
            fallback_burn_l_per_lap: Some(2.6),
            fallback_lap_time_ms: Some(89_500),
            pinned_plan_id: None,
            live_state: None,
        });

        let best = &plans[0];
        assert!(best.is_feasible);
        assert_eq!(best.stops, 1);
    }
}
