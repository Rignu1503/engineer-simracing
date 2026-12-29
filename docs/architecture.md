# Arquitectura — FDA Race Engineer (100% Rust + Tauri v2)

FDA Race Engineer usa una arquitectura **Hexagonal (Ports & Adapters)** escrita íntegramente en **Rust** y empaquetada con **Tauri v2**, manteniendo el núcleo estratégico desacoplado de Assetto Corsa, la voz y la interfaz React.

## Capas principales (`desktop/src-tauri/src/`)

1. **`core/`**: Modelos inmutables serializables (`TelemetryFrame`, `FuelStrategySnapshot`, `PitStopPlan`, `RadioMessage`, `LapComparisonResult`), errores tipados (`thiserror`) y `EngineerRuntime` (hilo de sondeo 50 Hz AC1 / 10 Hz Replay + emisor de eventos Tauri `"engineer:snapshot"` a 10 Hz).
2. **`simulators/`**: Traits `SimulatorAdapter` y `PitStopExecutor`.
   - `assetto_corsa/`: Shared Memory `windows-sys` (`OpenFileMappingW` / `MapViewOfFile` read-only), monitor de proceso `AcProcessMonitor` (`acs.exe` / `acs_x86.exe`), autodetección de AC1 en discos internos/externos (`C:`–`Z:` + `libraryfolders.vdf`), desencriptador `data.acd` + `tyres.ini`, actualización de `last.sp` (`[PRESET_0]`) y automatización `AcQuickPitsExecutor`.
   - `replay/`: `TelemetryReplayAdapter` explícito (`SourceMode::Replay`).
3. **`telemetry/`**: `LapTracker`, `FuelConsumptionTracker`, `TelemetryProcessor` y `LapTraceRecorder` (muestreo espacial 3D cada 5 m) con buffers acotados (`VecDeque`).
4. **`analysis/`**: `corner_detector.rs`, `comparator.rs`, `reference_io.rs` (formato `.fdalap` + SHA-256 de setups `.ini`) y `track_geometry.rs` (parser binario 3D `fast_lane.ai` con caché LRU acotada).
5. **`strategy/`**: Cálculos puros deterministas (`calculator.rs`, `planner.rs`).
6. **`pitstop/`**: `validator.rs` y máquina de estados `PitStopCoordinator` (`IDLE -> AWAITING_CONFIRMATION -> CONFIRMED | CANCELLED`).
7. **`ai/`**: `intent_parser.rs` (regex precompiladas en español + normalización de números hablados) y `response_builder.rs`.
8. **`voice/`**: `ptt_input.rs` (listener nativo Win32/WinMM/XInput a 50 Hz para teclado y volante), `tts.rs` (Piper ONNX + respaldo Windows SAPI) y `stt.rs` (WASAPI `cpal` + AGC + `whisper-cli.exe` + gramática cerrada SAPI de respaldo).
9. **`config/` & `storage/`**: JSON con caché en memoria acotada en `%APPDATA%\FDA Race Engineer\config\` y SQLite embebido (`rusqlite` + `WAL` + índices secundarios) en `%APPDATA%\FDA Race Engineer\sessions\fda_sessions.db`.
10. **`desktop/src/`**: Consola React 19 + TypeScript estricto (`noUnusedLocals` / `noUnusedParameters`) + Tailwind v4 + Three.js modularizado (`track3dSceneBuilder.ts`) + Zustand con paleta oficial FDA.
