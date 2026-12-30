//! Portable .fdalap export/import, local AC1 setup .ini discovery, SHA-256 hashing & compatibility check.

use crate::core::errors::DomainError;
use crate::core::models::{
    AcSetupFileInfo, CompatibilityReport, FdaLapFile, SetupCompatibility,
};

pub const FDALAP_FORMAT_VERSION: u32 = 1;

/// Pure-Rust FIPS 180-4 SHA-256 hex digest (zero external crates needed).
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut hex = String::with_capacity(64);
    for word in h {
        hex.push_str(&format!("{word:08x}"));
    }
    hex
}

pub fn serialize_fdalap(file: &FdaLapFile) -> Result<String, DomainError> {
    serde_json::to_string_pretty(file)
        .map_err(|e| DomainError::Storage(format!("Error serializando .fdalap: {e}")))
}

pub fn parse_fdalap(json_text: &str) -> Result<FdaLapFile, DomainError> {
    let parsed: FdaLapFile = serde_json::from_str(json_text)
        .map_err(|e| DomainError::Storage(format!("Archivo .fdalap inválido: {e}")))?;
    if parsed.format_version != FDALAP_FORMAT_VERSION {
        return Err(DomainError::Storage(format!(
            "Versión de formato .fdalap no soportada: {}",
            parsed.format_version
        )));
    }
    if parsed.trace.len() < 10 {
        return Err(DomainError::Storage(
            "El archivo .fdalap no contiene suficientes muestras de trazada.".into(),
        ));
    }
    Ok(parsed)
}

pub struct TargetLapCompatibility<'a> {
    pub car_model: &'a str,
    pub track_name: &'a str,
    pub track_config: &'a str,
    pub compound: &'a str,
    pub setup_hash: Option<&'a str>,
    pub setup_trim_hash: Option<&'a str>,
    pub road_temp_c: Option<f32>,
}

pub struct ReferenceLapCompatibility<'a> {
    pub car_model: &'a str,
    pub track_name: &'a str,
    pub track_config: &'a str,
    pub compound: &'a str,
    pub setup_name: &'a str,
    pub setup_hash: Option<&'a str>,
    pub setup_trim_hash: Option<&'a str>,
    pub road_temp_c: Option<f32>,
}

pub fn check_compatibility(
    target: &TargetLapCompatibility<'_>,
    reference: &ReferenceLapCompatibility<'_>,
) -> CompatibilityReport {
    let same_car = target.car_model.eq_ignore_ascii_case(reference.car_model);
    let same_track = target.track_name.eq_ignore_ascii_case(reference.track_name)
        && target
            .track_config
            .eq_ignore_ascii_case(reference.track_config);

    let mut notices = Vec::new();
    if !target.compound.is_empty()
        && !reference.compound.is_empty()
        && !target.compound.eq_ignore_ascii_case(reference.compound)
    {
        notices.push(format!(
            "Compuesto distinto: tú {} vs referencia {}.",
            target.compound, reference.compound
        ));
    }
    if let (Some(t), Some(r)) = (target.road_temp_c, reference.road_temp_c) {
        if (t - r).abs() > 4.0 {
            notices.push(format!(
                "Temperatura de pista distinta: {t:.1} °C vs {r:.1} °C en referencia."
            ));
        }
    }

    if !same_car || !same_track {
        notices.insert(
            0,
            format!(
                "Referencia grabada en {} / {} (actual: {} / {}).",
                reference.car_model, reference.track_name, target.car_model, target.track_name
            ),
        );
        return CompatibilityReport {
            status: SetupCompatibility::CarOrTrackMismatch,
            headline: "Coche o circuito diferente".to_string(),
            notices,
        };
    }

    match (target.setup_hash, reference.setup_hash) {
        (Some(th), Some(rh)) if !th.is_empty() && !rh.is_empty() && th == rh => {
            let trim_differs = match (target.setup_trim_hash, reference.setup_trim_hash) {
                (Some(tt), Some(rt)) if !tt.is_empty() && !rt.is_empty() => tt != rt,
                _ => false,
            };
            if trim_differs {
                notices.push(format!(
                    "Mismo chasis mecánico que «{}», con ajustes finos de pista (presiones/TC/ABS).",
                    reference.setup_name
                ));
                CompatibilityReport {
                    status: SetupCompatibility::SameChassisTrimModified,
                    headline: format!(
                        "Mismo chasis ({}) · ajuste fino modificado",
                        reference.setup_name
                    ),
                    notices,
                }
            } else {
                CompatibilityReport {
                    status: SetupCompatibility::ExactSetupMatch,
                    headline: format!("Mismo coche, circuito y setup ({})", reference.setup_name),
                    notices,
                }
            }
        }
        (Some(th), Some(rh)) if !th.is_empty() && !rh.is_empty() && th != rh => {
            notices.push(format!(
                "La huella mecánica del setup activo difiere de la referencia ({}).",
                reference.setup_name
            ));
            CompatibilityReport {
                status: SetupCompatibility::DifferentSetup,
                headline: "Mismo coche y circuito · setup mecánico distinto".to_string(),
                notices,
            }
        }
        _ => {
            notices.push(
                "Selecciona o guarda tu setup .ini en Assetto Corsa para validar la huella mecánica."
                    .to_string(),
            );
            CompatibilityReport {
                status: SetupCompatibility::SameCarTrackSetupUnverified,
                headline: "Mismo coche y circuito · setup sin verificar".to_string(),
                notices,
            }
        }
    }
}

pub fn list_ac_setup_files(car_model: &str, track_name: &str) -> Vec<AcSetupFileInfo> {
    crate::analysis::setup_validator::discover_ac_setup_files(car_model, track_name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::models::TraceSample;

    #[test]
    fn sha256_matches_nist_abc_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn fdalap_round_trip_and_compatibility_reports() {
        let samples: Vec<TraceSample> = (0..12)
            .map(|i| TraceSample {
                distance_m: (i * 10) as f32,
                normalized_pos: i as f32 / 12.0,
                lap_time_ms: i * 100,
                speed_kmh: 200.0,
                gas: 1.0,
                brake: 0.0,
                steer_angle: 0.0,
                acc_g_lat: 0.0,
                acc_g_lon: 0.0,
                slip_front: 0.03,
                slip_rear: 0.03,
                pos_x: i as f32,
                pos_y: 0.0,
                pos_z: 0.0,
                gear: 4,
            })
            .collect();

        let file = FdaLapFile {
            format_version: FDALAP_FORMAT_VERSION,
            driver_name: "Ana FDA".into(),
            car_model: "ks_ferrari_488_gt3".into(),
            track_name: "monza".into(),
            track_config: String::new(),
            lap_time_ms: 106_820,
            tyre_compound: "Medium".into(),
            road_temp_c: Some(33.0),
            surface_grip: Some(0.99),
            setup_name: "FDA Fixed v2".into(),
            setup_hash: Some("deadbeef".into()),
            setup_trim_hash: Some("trim123".into()),
            setup_parameters: Default::default(),
            track_length_m: 5793.0,
            exported_at_ms: 1,
            trace: samples,
        };
        let json = serialize_fdalap(&file).unwrap();
        let parsed = parse_fdalap(&json).unwrap();
        assert_eq!(parsed.driver_name, "Ana FDA");
        assert_eq!(parsed.trace.len(), 12);

        let reference = ReferenceLapCompatibility {
            car_model: &parsed.car_model,
            track_name: &parsed.track_name,
            track_config: &parsed.track_config,
            compound: &parsed.tyre_compound,
            setup_name: &parsed.setup_name,
            setup_hash: parsed.setup_hash.as_deref(),
            setup_trim_hash: parsed.setup_trim_hash.as_deref(),
            road_temp_c: parsed.road_temp_c,
        };

        let exact = check_compatibility(
            &TargetLapCompatibility {
                car_model: "ks_ferrari_488_gt3",
                track_name: "monza",
                track_config: "",
                compound: "Medium",
                setup_hash: Some("deadbeef"),
                setup_trim_hash: Some("trim123"),
                road_temp_c: Some(34.0),
            },
            &reference,
        );
        assert_eq!(exact.status, SetupCompatibility::ExactSetupMatch);

        let trim_mod = check_compatibility(
            &TargetLapCompatibility {
                car_model: "ks_ferrari_488_gt3",
                track_name: "monza",
                track_config: "",
                compound: "Medium",
                setup_hash: Some("deadbeef"),
                setup_trim_hash: Some("trim_other"),
                road_temp_c: Some(34.0),
            },
            &reference,
        );
        assert_eq!(trim_mod.status, SetupCompatibility::SameChassisTrimModified);

        let diff_setup = check_compatibility(
            &TargetLapCompatibility {
                car_model: "ks_ferrari_488_gt3",
                track_name: "monza",
                track_config: "",
                compound: "Medium",
                setup_hash: Some("otherhash"),
                setup_trim_hash: None,
                road_temp_c: Some(34.0),
            },
            &reference,
        );
        assert_eq!(diff_setup.status, SetupCompatibility::DifferentSetup);

        let mismatch = check_compatibility(
            &TargetLapCompatibility {
                car_model: "ks_porsche_911_gt3_r_2016",
                track_name: "spa",
                track_config: "",
                compound: "Soft",
                setup_hash: None,
                setup_trim_hash: None,
                road_temp_c: Some(25.0),
            },
            &reference,
        );
        assert_eq!(mismatch.status, SetupCompatibility::CarOrTrackMismatch);
    }
}
