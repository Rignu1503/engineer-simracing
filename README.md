# FDA Race Engineer (100% Rust + Tauri v2)

[![CI & Windows Build](https://github.com/Rignu1503/engineer-simracing/actions/workflows/ci-and-build.yml/badge.svg)](https://github.com/Rignu1503/engineer-simracing/actions/workflows/ci-and-build.yml)

Ingeniero virtual de competición exclusivo para **FDA (Federación De Automovilismo)**, compilado en **Rust nativo + Tauri v2 + React 19/TypeScript** en un único ejecutable `.exe` e instalador de Windows — **sin Python, sin consola negra y con mínimo consumo de RAM (~30–60 MB en reposo)**.

## Qué incluye esta versión

- **Integración nativa Assetto Corsa (AC1) en Rust:** Lectura read-only de Windows Shared Memory (`Local\acpmf_physics`, `Local\acpmf_graphics`, `Local\acpmf_static`) mediante `OpenFileMappingW` + `MapViewOfFile` (nunca crea segmentos vacíos si AC1 está cerrado).
- **Soporte completo para discos externos:** La telemetría en vivo lee la RAM del sistema sin importar en qué disco esté instalado AC1. Además, el motor escanea **todos los discos conectados (`C:` a `Z:`)** y `libraryfolders.vdf` de Steam para autodetectar `tyres.ini` y `pitstop.ini` (también editable y con botón **Detectar** en Configuración).
- **Modo Replay explícito:** Etiquetado visiblemente como **`REPLAY (GRABADO)`** para pruebas y demostración sin el simulador abierto.
- **Procesador de telemetría y motor estratégico determinista:** Detección de vueltas limpias, exclusión de in-laps/out-laps/repostajes, ritmo y tendencia, autonomía límite y segura con margen, ventana óptima y comparativa 0 / 1 / 2 paradas.
- **Pit Stop — Nivel 1 Asistido Seguro:** Validación de litros contra `maxFuel`, compuesto y máquina de estados con **confirmación obligatoria del piloto**.
- **Comunicación por voz local (CPU-first, sin LLM en MVP):**
  - Parser determinista rápido en español que distingue **consultas** y **órdenes**.
  - Captura nativa WASAPI Push-to-Talk (`cpal`, tecla `F8` por defecto o botón en UI) con transcripción offline opcional vía `whisper-cli.exe` (`whisper.cpp`).
  - Síntesis de voz offline: **Piper ONNX** si se instala en `%APPDATA%\FDA Race Engineer\models\piper\`, con respaldo automático a **Windows SAPI (`System.Speech`)** en español.
  - Push-to-Talk nativo a 50 Hz compatible con teclado y **botones/POV de volante o caja de botones** (`winmm.dll` / `XInput`).
- **Análisis de Trazadas 2D y Visor 3D (Three.js):** Grabación automática cada 5 m en SQLite, detección de pérdida de tiempo por curva, lectura de bordes reales 3D `fast_lane.ai` de AC1, cámaras 3D de persecución/aérea/capó con vista doble o fantasma, carteles 3D de frenada (`150m / 100m / 50m`) e intercambio `.fdalap` con verificación SHA-256 de setups `.ini`.
- **Interfaz oficial FDA:** Paleta oficial (`#0B0B0B`, `#1F1F1F`, `#2A2A2A`, `#E10600`, `#8B0000`, `#FFFFFF`, `#A8A8A8`), `Space Grotesk` + `JetBrains Mono` (`tabular-nums`) e icono de aplicación generado desde el logo oficial de FDA.

## Ejecutables e instalador generados

Tras compilar con `pnpm --dir desktop tauri build`:

- **Ejecutable portable:** `desktop\src-tauri\target\release\fda-race-engineer.exe`
- **Instalador Windows (NSIS):** `desktop\src-tauri\target\release\bundle\nsis\FDA Race Engineer_0.1.0_x64-setup.exe`
- **Instalador Windows (MSI):** `desktop\src-tauri\target\release\bundle\msi\FDA Race Engineer_0.1.0_x64_en-US.msi`
- **Sonda CLI AC1:** `desktop\src-tauri\target\release\ac1-probe.exe`

## Voz offline opcional (Whisper.cpp / Piper)

Los archivos se buscan en `%APPDATA%\FDA Race Engineer\models\` (o junto al `.exe` en `models\`):

- **Reconocimiento de voz (STT):** coloca `whisper-cli.exe` y `ggml-base.bin` (o `ggml-tiny.bin` / `ggml-small.bin`) en `models\whisper\`.
- **Voz neural (TTS Piper):** coloca `piper.exe` y una voz en español `.onnx` + `.onnx.json` en `models\piper\`. Si no está presente, FDA usa automáticamente **Windows SAPI** en español sin configuración adicional.

## Comandos de desarrollo y verificación

```powershell
# Pruebas unitarias en Rust
cargo test --manifest-path desktop/src-tauri/Cargo.toml

# Análisis estático estricto en Rust
cargo clippy --manifest-path desktop/src-tauri/Cargo.toml --all-targets -- -D warnings

# Frontend TypeScript + Vitest
pnpm --dir desktop exec tsc --noEmit
pnpm --dir desktop test -- --run

# Compilar .exe e instaladores oficiales de Windows
pnpm --dir desktop tauri build
```

## Documentación técnica

- [docs/architecture.md](docs/architecture.md)
- [docs/ac1_shared_memory_notes.md](docs/ac1_shared_memory_notes.md)
- [docs/pitstop_limitations.md](docs/pitstop_limitations.md)

## Licencia

Uso exclusivo para **FDA (Federación De Automovilismo)** — Todos los derechos reservados. Consulta los términos completos en [LICENSE](LICENSE).
