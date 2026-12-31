# FDA Race Engineer (100% Rust + Tauri v2)

[![CI & Windows Build](https://github.com/Rignu1503/engineer-simracing/actions/workflows/ci-and-build.yml/badge.svg)](https://github.com/Rignu1503/engineer-simracing/actions/workflows/ci-and-build.yml)

Ingeniero virtual de competición exclusivo para **FDA (Federación De Automovilismo)**, compilado en **Rust nativo + Tauri v2 + React 19/TypeScript + Three.js** en un único ejecutable `.exe` e instalador de Windows — **sin Python, sin consola negra y con mínimo consumo de RAM (~30–60 MB en reposo)**.

## Qué incluye esta versión

### 1. Integración nativa con Assetto Corsa (AC1)
- **Shared Memory read-only en Rust:** Lectura de `Local\acpmf_physics`, `Local\acpmf_graphics` y `Local\acpmf_static` mediante `OpenFileMappingW` + `MapViewOfFile` (nunca crea segmentos vacíos si AC1 está cerrado y se desconecta limpiamente al cerrar el juego).
- **Soporte completo para discos externos:** La telemetría en vivo lee la RAM del sistema sin importar en qué unidad esté instalado AC1. Además, escanea **todos los discos conectados (`C:` a `Z:`)** y `libraryfolders.vdf` de Steam para autodetectar `tyres.ini`, `pitstop.ini` y `fast_lane.ai`.
- **Histórico persistente por coche y circuito (SQLite):** Guarda automáticamente todas las sesiones de práctica, clasificación y carrera, el Mejor Teórico histórico, la mejor vuelta personal y el seguimiento de setups `.ini` (`chassis_hash` y `trim_hash`) con tabla comparativa de rendimiento.

### 2. Optimizador Multivariable de Estrategias de Carrera (`Estrategia` + `En Pista`)
- **Simulador Pre-Carrera (Parrilla) y En Vivo:** Evalúa secuencias legales de **0 a 3 paradas** minimizando el **tiempo total hasta la bandera a cuadros** (ritmo base, degradación acumulada, *cliff* de agarre, penalización por peso de combustible y pérdida de pit lane + servicio).
- **Modelos empíricos por compuesto (cero datos inventados):** Regresión lineal (OLS) corregida por masa de combustible sobre tus vueltas limpias en SQLite, identificación de la **rueda limitante** (`FL/FR/RL/RR`) y fusión automática en vivo para adaptarse a servidores con multiplicadores (`2x`) de desgaste o consumo. Los compuestos sin rodaje se marcan honestamente como *«Sin datos de práctica»* (con opción de estimación manual).
- **Reglamentos FDA personalizables:** 3 plantillas base (*Sprint*, *Feature con 1 parada obligatoria*, *Endurance*) + guardado de reglamentos propios en SQLite (duración por vueltas o tiempo `+1 vta extra`, ventana de boxes, compuestos distintos obligatorios y cronómetro automático de tránsito por pit lane).
- **Asesor Táctico en Vivo:** Detecta oportunidades de **Fuel Save (Lift & Coast)** cuando ahorrar `<= 12%` evita una parada completa, alerta sobre desviaciones de desgaste real vs. práctica y estima ganancia de *undercut* en 2 vueltas.
- **Sincronización con Boxes (`PitStopManager`):** Botón **Cargar en Box** y comando de voz para precargar compuesto, litros exactos y vuelta objetivo manteniendo **siempre la confirmación obligatoria del piloto**.

### 3. Análisis y Trazadas 2D / 3D (Three.js)
- **Geometría calibrada de pista:** Proyección bilineal sobre la superficie 3D real (`fast_lane.ai`, cacheado en SQLite `track_ribbons` para seguir funcionando incluso con el disco externo desconectado) y trazadas cada `3.5 m` con interpolación cúbica *Catmull-Rom*.
- **Comparativas avanzadas:** Diferencias de trazada 2D con zoom/rotación/ajustes, gráfica **Diff vs Ref** con *Zona de enfoque*, visor 3D con **ambos autos en fantasma**, vista doble con carteles de frenada (`150m / 100m / 50m`), segmentos interactivos, **Mejor Teórico** e intercambio `.fdalap` con validación de setups `.ini`.

### 4. Comunicación por Voz Contextual e IA Local Opcional
- **Motor DSP + Whisper.cpp warm + NLU fonético en español:** Captura nativa WASAPI Push-to-Talk (`cpal`, tecla `F8` por defecto o **botón/POV de volante o caja de botones** vía `winmm.dll`/`XInput`) con filtrado de ruido/FFB y transcripción offline.
- **Diálogos dinámicos editables (`0 MB RAM extra`):** Catálogo externo con recarga en caliente en `%APPDATA%\FDA Race Engineer\config\dialogues_es.json`, brevedad adaptativa (`race_concise` en carrera vs `detailed` en práctica), rotación anti-repetición, **memoria conversacional corta** (*«Repíteme el último mensaje»*, *«¿Y las presiones?»*) y **silencio temporal por vueltas** (*«Silencio en radio por 2 vueltas»*).
- **Modo IA Conversacional Local opcional (`IA ON / IA OFF`):** Integración supervisada de `llama-server.exe` con **Qwen2.5-1.5B-Instruct Q4_K_M** (`0 MB RAM` apagado; `~1.1 GB RAM` encendido) estrictamente anclado a los datos verificados en JSON (`null` explícito cuando falta telemetría, cero alucinaciones).
- **Síntesis de voz offline:** **Piper ONNX** si se instala en `%APPDATA%\FDA Race Engineer\models\piper\`, con respaldo automático a **Windows SAPI (`System.Speech`)** en español.
- **Interfaz oficial FDA:** Diseño oscuro (`#0B0B0B`, `#161616`, `#1F1F1F`, `#E10600`), `Space Grotesk` + `JetBrains Mono` (`tabular-nums`), scroll vertical optimizado en la vista principal, en el chat de radio y en el panel interactivo `?` (*Oraciones disponibles*).

## Ejecutables e instaladores generados

Los binarios oficiales de Windows se publican automáticamente en [**GitHub Releases**](https://github.com/Rignu1503/engineer-simracing/releases) al crear un tag `v*`, o se generan localmente con `pnpm --dir desktop tauri build`:

- **Ejecutable portable:** `desktop\src-tauri\target\release\fda-race-engineer.exe`
- **Instalador Windows (NSIS):** `desktop\src-tauri\target\release\bundle\nsis\FDA Race Engineer_0.1.1_x64-setup.exe`
- **Instalador Windows (MSI):** `desktop\src-tauri\target\release\bundle\msi\FDA Race Engineer_0.1.1_x64_en-US.msi`
- **Sonda CLI AC1:** `desktop\src-tauri\target\release\ac1-probe.exe`

## Voz e IA local opcional (Whisper.cpp / Piper / Llama.cpp)

Los archivos se buscan en `%APPDATA%\FDA Race Engineer\models\` (o junto al `.exe` en `models\`):

- **Reconocimiento de voz (STT):** coloca `whisper-server.exe` / `whisper-cli.exe` y `ggml-base.bin` (o `ggml-tiny.bin` / `ggml-small.bin`) en `models\whisper\`.
- **Voz neural (TTS Piper):** coloca `piper.exe` y una voz en español `.onnx` + `.onnx.json` en `models\piper\`. Si no está presente, FDA usa automáticamente **Windows SAPI** en español.
- **Modo IA Local (opcional — instalación en 1 clic):** desde **Configuración → Modo IA Conversacional Local**, pulsa **`Instalar IA (~1.1 GB)`** para descargar e instalar automáticamente `llama-server.exe` y `qwen2.5-1.5b-instruct-q4_k_m.gguf` en `models\llm\` con barra de progreso. También puedes configurar rutas personalizadas manualmente.

## Comandos de desarrollo y verificación

```powershell
# Análisis estático estricto en Rust
cargo clippy --manifest-path desktop/src-tauri/Cargo.toml --all-targets -- -D warnings

# Pruebas unitarias y de integración en Rust (98 tests)
cargo test --manifest-path desktop/src-tauri/Cargo.toml

# Frontend TypeScript + Vitest (47 tests)
pnpm --dir desktop exec tsc --noEmit
pnpm --dir desktop test -- --run

# Compilar .exe e instaladores oficiales de Windows
pnpm --dir desktop tauri build
```

## Documentación técnica y guías

- [docs/guia_piloto.md](docs/guia_piloto.md) — Guía rápida para pilotos de simracing
- [docs/roadmap.md](docs/roadmap.md) — Próximos alcances (incluye compatibilidad futura con Real Penalty)
- [docs/architecture.md](docs/architecture.md)
- [docs/ac1_shared_memory_notes.md](docs/ac1_shared_memory_notes.md)
- [docs/pitstop_limitations.md](docs/pitstop_limitations.md)

## Licencia

Uso exclusivo para **FDA (Federación De Automovilismo)** — Todos los derechos reservados. Consulta los términos completos en [LICENSE](LICENSE).
