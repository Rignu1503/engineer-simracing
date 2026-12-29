# Limitaciones del Sistema de Paradas en Boxes (Assetto Corsa AC1)

## Hallazgo técnico verificado

Assetto Corsa original (AC1) **no** ofrece una API pública nativa para modificar dinámicamente los parámetros de la próxima parada en boxes durante la carrera:

- **Shared Memory (`acpmf_*`):** estrictamente de solo lectura.
- **UDP Remote Telemetry (`9996`):** no acepta comandos de pit stop.
- **Python Apps API (`ac` / `acsys`, Python 3.3.5 embebido):** no incluye funciones para escribir combustible, compuesto o reparaciones en Quick Pits.
- **Custom Shaders Patch (CSP) Lua SDK público (`acc-lua-sdk`):** no expone una función directa estándar `setPitstop()` / `setFuel()` para controlar el menú nativo de parada.

## Estrategia segura implementada en FDA Race Engineer

### Nivel 1 — Modo Asistido Seguro (activo en MVP)
1. El piloto solicita una parada por voz o interfaz.
2. El **Strategy Engine** y **PitStopValidator** comprueban combustible, capacidad del tanque (`maxFuel`), compuesto y vuelta objetivo.
3. El **PitStopCoordinator** entra en `AWAITING_CONFIRMATION` y solicita confirmación explícita.
4. Tras la confirmación del piloto, `AssistedPitStopExecutor` genera la lista de verificación exacta y la confirma por voz y pantalla para que el piloto la aplique en Quick Pits sin riesgo de desincronización.

### Nivel 2 — Automatización UI Quick Pits (Post-MVP, opt-in)
Puede incorporarse como un nuevo `PitStopExecutor` basado en inyección de teclado (`SendInput`) sobre el menú Quick Pits, únicamente cuando:
- El usuario lo habilite explícitamente.
- AC1 esté en primer plano (ventana / sin bordes).
- `USE_MOUSE_PITSTOP=0` en `system/cfg/pitstop/pitstop.ini`.
- Exista confirmación previa y advertencia clara de que **no hay readback** de la selección actual en el menú.
