# Notas de Shared Memory — Assetto Corsa (AC1)

## Bloques de memoria mapeados (solo lectura)

- `Local\acpmf_physics`: ~333 Hz — velocidad, RPM, marcha (`0=R, 1=N, 2=1ª...`), combustible (`fuel`), temperaturas (`tyreCoreTemperature`, `tyreTempI/M/O`), presiones, desgaste (`tyreWear`), aire y pista (`airTemp`, `roadTemp`).
- `Local\acpmf_graphics`: ~60 Hz — estado (`AC_OFF=0, AC_REPLAY=1, AC_LIVE=2, AC_PAUSE=3`), sesión, tiempos, posición, vueltas completadas, `tyreCompound` activo, `isInPit`, `isInPitLane`, `surfaceGrip`, bandera.
- `Local\acpmf_static`: por sesión — `carModel`, `track`, `trackConfiguration`, `maxRpm`, `maxFuel`, `isTimedRace`, `hasExtraLap`, `pitWindowStart`, `pitWindowEnd`.

## Implementación en Rust (Windows)

- Se utiliza `windows_sys::Win32::System::Memory::OpenFileMappingW(FILE_MAP_READ, 0, name)` + `MapViewOfFile` y lectura segura `ptr::read_unaligned` hacia copias propias.
- RAII `Drop` libera `UnmapViewOfFile` y `CloseHandle` automáticamente.
- Funciona igual si Assetto Corsa está instalado en un **disco externo USB/SSD**, porque Shared Memory vive en RAM.

## Verificación en pista

Con Assetto Corsa abierto **en pista**, ejecuta:

```powershell
desktop\src-tauri\target\release\ac1-probe.exe
```

Imprime la ruta de instalación detectada en discos `C:`–`Z:` y el JSON en vivo de `TelemetryFrame`.
