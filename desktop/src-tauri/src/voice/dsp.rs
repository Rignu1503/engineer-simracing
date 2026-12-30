//! Pure audio DSP conditioning pipeline for simracing Push-to-Talk voice capture.
//!
//! Processing chain:
//! 1. Phase-safe smart mono downmix (preserves single-channel interfaces with silent right/unused channels)
//! 2. Optional manual pre-gain boost (`0..+18 dB`)
//! 3. 2nd-order Butterworth High-Pass Filter at `85 Hz` (eliminates desk/FFB wheel rumble & DC offset)
//! 4. 4th-order cascaded Butterworth Low-Pass Anti-Aliasing Filter at `7,200 Hz` + Windowed-Sinc `16 kHz` resampler
//! 5. Adaptive frame-energy VAD (`20 ms` frames) with pre/post speech margins
//! 6. Speech-gated soft-knee AGC (`-2.85 dBFS` target) + `tanh` soft limiter

use std::f32::consts::PI;

pub const TARGET_SAMPLE_RATE: u32 = 16_000;
const HPF_CUTOFF_HZ: f32 = 85.0;
const LPF_ANTIALIAS_HZ: f32 = 7_200.0;
const SINC_HALF_TAPS: isize = 6;
const VAD_FRAME_SAMPLES_16K: usize = 320; // 20 ms at 16 kHz
const VAD_MIN_SPEECH_RMS: f32 = 0.0011; // ~ -59 dBFS absolute floor
const VAD_PRE_ROLL_FRAMES: usize = 8; // 160 ms
const VAD_POST_ROLL_FRAMES: usize = 11; // 220 ms
const MIN_SPEECH_FRAMES: usize = 5; // 100 ms minimum active speech
const SILENCE_PAD_LEAD_MS: usize = 140;
const SILENCE_PAD_TAIL_MS: usize = 200;
const AGC_TARGET_PEAK: f32 = 0.72; // ~ -2.85 dBFS
const AGC_MAX_GAIN: f32 = 16.0; // ~ +24 dB max boost

#[derive(Debug, Clone)]
pub struct SpeechConditionReport {
    pub samples_16k: Vec<f32>,
    pub raw_rms_db: f32,
    pub peak_db: f32,
    pub noise_floor_db: f32,
    pub speech_duration_ms: u64,
    pub vad_passed: bool,
}

pub fn amplitude_to_dbfs(amp: f32) -> f32 {
    let clamped = amp.max(1.0e-5);
    (20.0 * clamped.log10()).clamp(-96.0, 6.0)
}

pub fn compute_rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples
        .iter()
        .map(|&s| {
            let v = f64::from(s);
            v * v
        })
        .sum();
    ((sum_sq / samples.len() as f64).sqrt() as f32).min(1.0)
}

/// Converts RMS amplitude (`0..1`) into an ergonomic UI meter percentage (`0..=100`)
/// mapped over `-55 dBFS .. -6 dBFS`.
pub fn rms_to_meter_pct(rms: f32) -> u8 {
    if rms <= 0.0005 {
        return 0;
    }
    let db = amplitude_to_dbfs(rms);
    let normalized = ((db + 55.0) / 49.0).clamp(0.0, 1.0);
    (normalized * 100.0).round() as u8
}

/// Multi-channel interleaved `f32` downmix that ignores dead/silent channels on USB headsets
/// and multi-input audio interfaces so active speech is never attenuated by unused channels.
pub fn downmix_smart_mono_f32(
    interleaved: &[f32],
    channels: usize,
    out: &mut Vec<f32>,
    max_samples: usize,
) {
    let ch = channels.max(1);
    if ch == 1 {
        let remaining = max_samples.saturating_sub(out.len());
        out.extend(interleaved.iter().take(remaining).copied());
        return;
    }

    for frame in interleaved.chunks_exact(ch) {
        if out.len() >= max_samples {
            break;
        }
        let mut active_sum = 0.0_f32;
        let mut active_count = 0_u32;
        let mut strongest = 0.0_f32;
        for &sample in frame {
            if sample.abs() > strongest.abs() {
                strongest = sample;
            }
            if sample.abs() > 1.0e-4 {
                active_sum += sample;
                active_count += 1;
            }
        }
        let mono = if active_count > 0 {
            active_sum / active_count as f32
        } else {
            strongest
        };
        out.push(mono);
    }
}

pub fn downmix_smart_mono_i16(
    interleaved: &[i16],
    channels: usize,
    out: &mut Vec<f32>,
    max_samples: usize,
) {
    let ch = channels.max(1);
    for frame in interleaved.chunks_exact(ch) {
        if out.len() >= max_samples {
            break;
        }
        let mut active_sum = 0.0_f32;
        let mut active_count = 0_u32;
        let mut strongest = 0.0_f32;
        for &raw in frame {
            let sample = f32::from(raw) / 32_768.0;
            if sample.abs() > strongest.abs() {
                strongest = sample;
            }
            if sample.abs() > 1.0e-4 {
                active_sum += sample;
                active_count += 1;
            }
        }
        let mono = if active_count > 0 {
            active_sum / active_count as f32
        } else {
            strongest
        };
        out.push(mono);
    }
}

pub fn apply_pre_gain_db(samples: &mut [f32], gain_db: f32) {
    let clamped_db = gain_db.clamp(0.0, 18.0);
    if clamped_db <= 0.05 {
        return;
    }
    let linear = 10.0_f32.powf(clamped_db / 20.0);
    for sample in samples.iter_mut() {
        *sample = (*sample * linear).clamp(-1.5, 1.5);
    }
}

#[derive(Clone, Copy)]
struct BiquadFilter {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl BiquadFilter {
    fn butterworth_highpass(cutoff_hz: f32, sample_rate_hz: f32) -> Self {
        let w0 = 2.0 * PI * (cutoff_hz / sample_rate_hz).clamp(0.0005, 0.45);
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / 2.0_f32.sqrt();
        let a0 = 1.0 + alpha;
        let b0 = ((1.0 + cos_w0) * 0.5) / a0;
        let b1 = -(1.0 + cos_w0) / a0;
        let b2 = b0;
        let a1 = (-2.0 * cos_w0) / a0;
        let a2 = (1.0 - alpha) / a0;
        Self {
            b0,
            b1,
            b2,
            a1,
            a2,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn butterworth_lowpass_q(cutoff_hz: f32, sample_rate_hz: f32, q: f32) -> Self {
        let w0 = 2.0 * PI * (cutoff_hz / sample_rate_hz).clamp(0.001, 0.48);
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / (2.0 * q);
        let a0 = 1.0 + alpha;
        let b1 = (1.0 - cos_w0) / a0;
        let b0 = b1 * 0.5;
        let b2 = b0;
        let a1 = (-2.0 * cos_w0) / a0;
        let a2 = (1.0 - alpha) / a0;
        Self {
            b0,
            b1,
            b2,
            a1,
            a2,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn process_in_place(&mut self, samples: &mut [f32]) {
        for x in samples.iter_mut() {
            let in_val = *x;
            let y = self.b0 * in_val + self.z1;
            self.z1 = self.b1 * in_val - self.a1 * y + self.z2;
            self.z2 = self.b2 * in_val - self.a2 * y;
            *x = y;
        }
    }
}

/// High-pass filters (`85 Hz`), anti-alias low-pass filters (`7.2 kHz` 4th-order Butterworth),
/// and resamples to `16,000 Hz` using a Blackman-windowed sinc kernel.
pub fn filter_and_resample_to_16k(raw_samples: &[f32], src_rate: u32) -> Vec<f32> {
    if raw_samples.is_empty() || src_rate == 0 {
        return Vec::new();
    }

    let mut filtered = raw_samples.to_vec();
    let sr = src_rate as f32;

    // Remove DC offset prior to IIR startup to avoid filter transient click
    let mean = filtered.iter().copied().sum::<f32>() / filtered.len() as f32;
    for s in &mut filtered {
        *s -= mean;
    }

    // 2nd-order Butterworth HPF @ 85 Hz strips desk/FFB wheel vibration
    if sr > 400.0 {
        let mut hpf = BiquadFilter::butterworth_highpass(HPF_CUTOFF_HZ, sr);
        hpf.process_in_place(&mut filtered);
    }

    if src_rate == TARGET_SAMPLE_RATE {
        return filtered;
    }

    // True 4th-order Butterworth Anti-Aliasing LPF (two cascaded biquad sections: Q=0.5412, Q=1.3066)
    let nyquist_guard = (TARGET_SAMPLE_RATE as f32 * 0.45).min(LPF_ANTIALIAS_HZ);
    if sr > nyquist_guard * 2.05 {
        let mut lpf1 = BiquadFilter::butterworth_lowpass_q(nyquist_guard, sr, 0.541_196_1);
        let mut lpf2 = BiquadFilter::butterworth_lowpass_q(nyquist_guard, sr, 1.306_563);
        lpf1.process_in_place(&mut filtered);
        lpf2.process_in_place(&mut filtered);
    }

    let ratio = src_rate as f64 / f64::from(TARGET_SAMPLE_RATE);
    let out_len = ((filtered.len() as f64) / ratio).round() as usize;
    let mut out = Vec::with_capacity(out_len);
    let max_idx = (filtered.len() - 1) as isize;

    for i in 0..out_len {
        let center = i as f64 * ratio;
        let base = center.floor() as isize;
        let frac = (center - base as f64) as f32;

        let mut acc = 0.0_f32;
        let mut weight_sum = 0.0_f32;
        for k in (-SINC_HALF_TAPS + 1)..=SINC_HALF_TAPS {
            let idx = (base + k).clamp(0, max_idx) as usize;
            let x = k as f32 - frac;
            let sinc = if x.abs() < 1.0e-5 {
                1.0
            } else {
                let pix = PI * x;
                pix.sin() / pix
            };
            // Blackman window over [-SINC_HALF_TAPS, SINC_HALF_TAPS]
            let win_pos = (x + SINC_HALF_TAPS as f32) / (2.0 * SINC_HALF_TAPS as f32);
            let window = if (0.0..=1.0).contains(&win_pos) {
                0.42 - 0.5 * (2.0 * PI * win_pos).cos() + 0.08 * (4.0 * PI * win_pos).cos()
            } else {
                0.0
            };
            let w = sinc * window;
            acc += filtered[idx] * w;
            weight_sum += w;
        }
        out.push(if weight_sum.abs() > 1.0e-5 {
            acc / weight_sum
        } else {
            filtered[base.clamp(0, max_idx) as usize]
        });
    }
    out
}

/// Runs full conditioning (pre-gain, HPF, anti-aliased 16 kHz resample, adaptive VAD trim,
/// speech-gated AGC, and silence padding) and returns acoustic telemetry for diagnostics.
pub fn process_raw_capture_to_16k(
    raw_mono: &[f32],
    src_rate: u32,
    mic_gain_boost_db: f32,
) -> SpeechConditionReport {
    if raw_mono.is_empty() || src_rate == 0 {
        return SpeechConditionReport {
            samples_16k: Vec::new(),
            raw_rms_db: -96.0,
            peak_db: -96.0,
            noise_floor_db: -96.0,
            speech_duration_ms: 0,
            vad_passed: false,
        };
    }

    let mut boosted = raw_mono.to_vec();
    apply_pre_gain_db(&mut boosted, mic_gain_boost_db);

    let samples_16k = filter_and_resample_to_16k(&boosted, src_rate);
    condition_speech_16k_with_report(&samples_16k)
}

pub fn condition_speech_16k_with_report(samples_16k: &[f32]) -> SpeechConditionReport {
    if samples_16k.is_empty() {
        return SpeechConditionReport {
            samples_16k: Vec::new(),
            raw_rms_db: -96.0,
            peak_db: -96.0,
            noise_floor_db: -96.0,
            speech_duration_ms: 0,
            vad_passed: false,
        };
    }

    let raw_rms = compute_rms(samples_16k);
    let raw_peak = samples_16k
        .iter()
        .map(|s| s.abs())
        .fold(0.0_f32, f32::max);

    let frame_rms: Vec<f32> = samples_16k
        .chunks(VAD_FRAME_SAMPLES_16K)
        .map(compute_rms)
        .collect();

    // Estimate background noise floor from the 20th-percentile quietest 20 ms frame
    let mut sorted_rms = frame_rms.clone();
    sorted_rms.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let p20_idx = (sorted_rms.len() / 5).min(sorted_rms.len().saturating_sub(1));
    let mut noise_floor = sorted_rms.get(p20_idx).copied().unwrap_or(0.0);

    // When a clip is continuous speech (no quiet background frames, min/max frame ratio > 0.55),
    // avoid mistaking steady voice energy for stationary room noise.
    let max_frame_rms = sorted_rms.last().copied().unwrap_or(0.0);
    if max_frame_rms > VAD_MIN_SPEECH_RMS * 3.0 && noise_floor > max_frame_rms * 0.55 {
        noise_floor = VAD_MIN_SPEECH_RMS * 0.5;
    }

    let vad_threshold = (noise_floor * 2.25).max(VAD_MIN_SPEECH_RMS);
    let active_frames: Vec<bool> = frame_rms.iter().map(|&r| r >= vad_threshold).collect();
    let speech_frame_count = active_frames.iter().filter(|&&a| a).count();
    let speech_duration_ms = (speech_frame_count * 20) as u64;

    let first_active = active_frames.iter().position(|&a| a);
    let last_active = active_frames.iter().rposition(|&a| a);

    let vad_passed = speech_frame_count >= MIN_SPEECH_FRAMES
        && raw_peak >= VAD_MIN_SPEECH_RMS * 2.0
        && first_active.is_some();

    if !vad_passed {
        return SpeechConditionReport {
            samples_16k: Vec::new(),
            raw_rms_db: amplitude_to_dbfs(raw_rms),
            peak_db: amplitude_to_dbfs(raw_peak),
            noise_floor_db: amplitude_to_dbfs(noise_floor),
            speech_duration_ms,
            vad_passed: false,
        };
    }

    let start_frame = first_active.unwrap_or(0).saturating_sub(VAD_PRE_ROLL_FRAMES);
    let end_frame = (last_active.unwrap_or(frame_rms.len() - 1) + VAD_POST_ROLL_FRAMES + 1)
        .min(frame_rms.len());

    let start_sample = (start_frame * VAD_FRAME_SAMPLES_16K).min(samples_16k.len());
    let end_sample = (end_frame * VAD_FRAME_SAMPLES_16K).min(samples_16k.len());
    let trimmed = &samples_16k[start_sample..end_sample];

    // Measure speech peak ONLY across active VAD frames so transient desk clicks or background hum
    // do not miscalibrate gain, and cap boost so noise floor never exceeds -25 dBFS (0.056).
    let mut speech_peak = 0.0_f32;
    for (frame_idx, chunk) in samples_16k.chunks(VAD_FRAME_SAMPLES_16K).enumerate() {
        if active_frames.get(frame_idx).copied().unwrap_or(false) {
            for &s in chunk {
                speech_peak = speech_peak.max(s.abs());
            }
        }
    }
    let noise_limited_max_gain = if noise_floor > 1.0e-4 {
        (0.056 / noise_floor).clamp(1.0, AGC_MAX_GAIN)
    } else {
        AGC_MAX_GAIN
    };
    let gain = if speech_peak > 1.0e-4 {
        (AGC_TARGET_PEAK / speech_peak).clamp(0.65, noise_limited_max_gain)
    } else {
        1.0
    };

    let lead_pad = (TARGET_SAMPLE_RATE as usize * SILENCE_PAD_LEAD_MS) / 1000;
    let tail_pad = (TARGET_SAMPLE_RATE as usize * SILENCE_PAD_TAIL_MS) / 1000;
    let mut out = Vec::with_capacity(lead_pad + trimmed.len() + tail_pad);
    out.resize(lead_pad, 0.0);
    for &s in trimmed {
        let amplified = s * gain;
        // Soft-knee limiter above 0.78 prevents harsh digital clipping
        let limited = if amplified.abs() > 0.78 {
            amplified.signum() * (0.78 + 0.20 * ((amplified.abs() - 0.78) / 0.20).tanh())
        } else {
            amplified
        };
        out.push(limited.clamp(-0.98, 0.98));
    }
    out.resize(out.len() + tail_pad, 0.0);

    SpeechConditionReport {
        samples_16k: out,
        raw_rms_db: amplitude_to_dbfs(raw_rms),
        peak_db: amplitude_to_dbfs(raw_peak),
        noise_floor_db: amplitude_to_dbfs(noise_floor),
        speech_duration_ms,
        vad_passed: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine_wave(freq_hz: f32, sample_rate: u32, duration_ms: usize, amp: f32) -> Vec<f32> {
        let total = (sample_rate as usize * duration_ms) / 1000;
        (0..total)
            .map(|i| {
                let t = i as f32 / sample_rate as f32;
                amp * (2.0 * PI * freq_hz * t).sin()
            })
            .collect()
    }

    #[test]
    fn highpass_85hz_attenuates_desk_ffb_rumble_while_preserving_speech_band() {
        let rumble_22hz = sine_wave(22.0, 48_000, 500, 0.40);
        let voice_1khz = sine_wave(1_000.0, 48_000, 500, 0.40);

        let rumble_out = filter_and_resample_to_16k(&rumble_22hz, 48_000);
        let voice_out = filter_and_resample_to_16k(&voice_1khz, 48_000);

        // Skip first 40ms transient
        let rumble_rms = compute_rms(&rumble_out[640..]);
        let voice_rms = compute_rms(&voice_out[640..]);

        assert!(
            rumble_rms < 0.04,
            "expected 22 Hz rumble strongly attenuated (<0.04), got {rumble_rms}"
        );
        assert!(
            voice_rms > 0.24,
            "expected 1 kHz speech preserved (>0.24), got {voice_rms}"
        );
    }

    #[test]
    fn antialiasing_lowpass_rejects_ultrasonic_rig_whine_before_16k_decimation() {
        // Without an anti-aliasing filter, 14,000 Hz at 48 kHz aliases straight to 2,000 Hz at 16 kHz!
        let high_whine_14khz = sine_wave(14_000.0, 48_000, 400, 0.50);
        let out_16k = filter_and_resample_to_16k(&high_whine_14khz, 48_000);
        let aliased_rms = compute_rms(&out_16k[640..]);
        assert!(
            aliased_rms < 0.025,
            "expected 14 kHz whine attenuated >24 dB before decimation, got rms={aliased_rms}"
        );
    }

    #[test]
    fn smart_mono_downmix_preserves_amplitude_on_dead_channel_headsets_and_interfaces() {
        // 2-channel USB headset adapter with speech on Left (0.04) and pure 0.0 on Right
        let mut stereo = Vec::new();
        for _ in 0..200 {
            stereo.push(0.04_f32);
            stereo.push(0.0_f32);
        }
        let mut mono = Vec::new();
        downmix_smart_mono_f32(&stereo, 2, &mut mono, 1000);
        assert_eq!(mono.len(), 200);
        assert!((compute_rms(&mono) - 0.04).abs() < 0.001);
    }

    #[test]
    fn vad_rejects_stationary_room_noise_and_boosts_quiet_speech() {
        // Pure tiny stationary noise (amplitude 0.0004 < VAD_MIN_SPEECH_RMS)
        let silence: Vec<f32> = (0..8_000)
            .map(|i| if i % 2 == 0 { 0.0003 } else { -0.0003 })
            .collect();
        let rejected = condition_speech_16k_with_report(&silence);
        assert!(!rejected.vad_passed);
        assert!(rejected.samples_16k.is_empty());

        // Quiet speech burst (400 ms @ 800 Hz, peak 0.03) inside 900 ms window with low room noise
        let mut clip = vec![0.0004_f32; 4_000]; // 250 ms pre noise
        clip.extend(sine_wave(800.0, 16_000, 400, 0.03));
        clip.extend(vec![-0.0004_f32; 4_000]); // 250 ms post noise

        let report = condition_speech_16k_with_report(&clip);
        assert!(report.vad_passed);
        assert!(report.speech_duration_ms >= 360);
        let peak = report
            .samples_16k
            .iter()
            .map(|s| s.abs())
            .fold(0.0_f32, f32::max);
        assert!(
            (0.45..=0.85).contains(&peak),
            "expected speech boosted near target peak 0.72, got {peak}"
        );
    }
}
