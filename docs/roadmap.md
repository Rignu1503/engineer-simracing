# Roadmap y Próximos Alcances — FDA Race Engineer

Documento vivo de funcionalidades planificadas para futuras versiones de **FDA Race Engineer**.

---

## Alcance Futuro Registrado: Compatibilidad con Real Penalty (Assetto Corsa)

> **Estado:** Guardado como alcance futuro (por investigar API/datos reales antes de implementar).

**Objetivo:** Integrar información del mod **Real Penalty** utilizado en ligas y campeonatos de Assetto Corsa para que el ingeniero pueda informar al piloto en tiempo real por voz y ajustar la estrategia de carrera sin inventar datos.

**Capacidades previstas (sujetas a lo que exponga Real Penalty / AC1 / CSP):**
1. **Límites de pista (*Cuts / Warnings*):** conteo de advertencias acumuladas vs. máximo permitido antes de sanción, con aviso por voz cuando el piloto esté cerca del límite.
2. **Sanciones activas:** detección de *Drive-Through*, *Stop & Go*, penalización de tiempo añadida al final de carrera o *Slow Down*.
3. **Impacto en estrategia de boxes (`strategy/`):** recordar cuántas vueltas quedan para cumplir la sanción en boxes y alertar si coincide o interfiere con la ventana de parada planificada.
4. **Nuevos comandos de voz:**
   - *«¿Cuántos warnings / cortes llevo?»*
   - *«¿Tengo alguna sanción activa?»*
   - *«¿Cuándo tengo que cumplir la penalización?»*
5. **Requisito técnico previo:** verificar los mecanismos reales de lectura disponibles (archivos locales/logs, app Python puente mínima o memoria compartida de Custom Shaders Patch) sin modificar ni interferir con el sistema antitrampas ni la lógica de Real Penalty.

---

## Otros Próximos Alcances

### 1. Gaps en tiempo real, tráfico y posición real de rivales (AC1 / CSP)
- Hoy Shared Memory estándar de AC1 no expone el intervalo en segundos con el líder ni con el coche de delante/atrás.
- **Solución prevista:** puente opcional ligero (vía Custom Shaders Patch / plugin Python solo lectura o UDP) para habilitar *«¿A cuánto está el de adelante?»*, *«¿Quién me viene detrás?»*, detección de tráfico para *undercut/overcut* y vuelta exacta del líder en carreras por tiempo.

### 2. Alertas proactivas automáticas por voz (sin necesidad de preguntar)
- Avisos inteligentes respetando el modo **Silencio por vueltas**:
  - Combustible crítico (`<= 2` vueltas seguras).
  - Ventana de parada abierta / *«Box esta vuelta»*.
  - Rueda limitante cerca del *cliff* o sobrecalentamiento sostenido.
  - Entrada en modo **Fuel Save** recomendado cuando ahorrar te evita una parada.

### 3. Overlay ligero dentro del juego (Widget AC1 / HUD)
- Mini overlay minimalista (siempre encima o widget nativo de AC1/CSP) para pilotos con pantalla única: muestra estado de radio/micrófono, próxima parada confirmada, vueltas de combustible y delta rápido sin salir del simulador.

### 4. Plataforma Multi-Simulador (arquitectura de adaptadores lista)
- Incorporar nuevos adaptadores independientes del motor principal:
  - **Assetto Corsa Competizione (ACC)**
  - **iRacing**
  - **rFactor 2 / Le Mans Ultimate**
  - **Automobilista 2**

### 5. Sincronización de Liga FDA y Vueltas de Referencia
- Compartir y comparar vueltas `.fdalap`, setups base aprobados y plantillas de reglamento FDA entre pilotos del equipo/campeonato.
- Comparativa rápida de ritmos por sector entre compañeros de equipo para entrenamiento previo a carrera.

### 6. Telemetría avanzada de neumáticos y balance
- Análisis automático de presiones óptimas (en frío vs. en caliente según temperatura de asfalto).
- Recomendaciones básicas de dirección de setup basadas en temperatura I/M/O (camber/presiones) y tendencia de subviraje/sobreviraje medida en pista.

---

*Uso exclusivo para **FDA (Federación De Automovilismo)**.*
