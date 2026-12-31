# Guía del Piloto — FDA Race Engineer

**FDA Race Engineer** es tu ingeniero de pista virtual para **Assetto Corsa (AC1)**. Te acompaña en práctica, clasificación y carrera: te canta combustible, desgaste real, estrategias de paradas, en qué curva pierdes tiempo y prepara tus paradas en boxes por voz mientras manejas.

Es ultra liviano (~30–60 MB de RAM en reposo), no mete lag al juego y funciona incluso si tienes Assetto Corsa instalado en un disco externo.

---

## 1. Primeros pasos (en 2 minutos)

1. **Descárgalo e instálalo** desde la sección de Releases del repositorio (`fda-race-engineer.exe` portable o el instalador `setup.exe` para Windows).
2. **Abre FDA Race Engineer** y entra a pista en Assetto Corsa (el programa se conecta automáticamente apenas sales del menú al coche; si cierras el juego, pasa solo a espera).
3. **Configura tu radio (ícono de engranaje arriba a la derecha):**
   - Elige tu micrófono (el del casco o escritorio) y pulsa **Probar micrófono (3 s)** para confirmar que te escucha limpio.
   - Asigna la tecla **Push-to-Talk** (`F8` por defecto) **o asigna un botón / POV directo de tu volante**.
   - Si quieres, activa el guardado/autoaplicado de boxes (*Quick Pits*).

> **Tip:** Si tienes poco tiempo o quieres que el ingeniero hable lo justo en carrera, deja la brevedad en modo **conciso** (frases cortas para no distraerte en frenada).

---

## 2. ¿Qué tienes en cada pantalla?

### En Pista (tu dashboard principal en vivo)
- **Combustible y autonomía real:** cuántas vueltas te quedan al límite y cuántas con margen de seguridad.
- **Rueda limitante y alertas:** te avisa qué rueda está sufriendo más (`FL`, `FR`, `RL`, `RR`), cuántas vueltas le quedan y si en carrera estás gastando más goma que en práctica.
- **Fuel Save (*Lift & Coast*):** si ahorrar un poco de gasolina te evita una parada completa, te dice **exactamente cuánto bajar por vuelta** y cuántos segundos netos ganas.
- **Próxima parada (Boxes):** lee los compuestos reales del coche, valida que el combustible quepa en el tanque y **siempre te pide confirmar** antes de tocar el menú de boxes de AC1.
- **Radio del Ingeniero:** chat con historial, botón **`?`** para ver o enviar frases con un clic y botón **`IA ON / IA OFF`** (apagado por defecto para no gastar RAM).

### Estrategia (Pre-Carrera y En Vivo)
- **Simulador de paradas (0 a 3 paradas):** calcula qué estrategia te lleva **más rápido a la bandera a cuadros** teniendo en cuenta ritmo, degradación, peso del combustible y el tiempo real que pierdes pasando por el pit lane.
- **Aprende de tus propias vueltas:** usa tus sesiones reales de práctica (sin inventar números). Si nunca probaste un compuesto (por ejemplo `Hard`), te lo dice tal cual (*«Sin datos de práctica»*) y te deja poner una estimación manual si quieres simularlo.
- **Plantillas de campeonato FDA:** trae **Sprint**, **Feature (1 parada obligatoria)** y **Endurance** (por vueltas o por tiempo `+1 vuelta extra`). Puedes crear y guardar tus propias reglas.
- **En 1 clic:** te calcula **con cuántos litros salir en parrilla**, y con **Cargar en Box** manda la próxima parada directo a la pestaña *En Pista* (pendiente de tu confirmación).

### Análisis y Trazadas (después de rodar)
- **Historial automático por coche y circuito:** guarda tus prácticas, qualys y carreras, tu **Mejor Personal**, tu **Mejor Teórico** (sumando tus mejores sectores) y cuánto potencial tienes para bajar.
- **Comparativa de setups (`.ini`):** identifica qué setup usaste en cada sesión y te dice exactamente cuántos milisegundos ganaste o perdiste frente a tu setup base.
- **Trazadas 2D y 3D:** mapa calibrado sobre el asfalto real del circuito, gráfica de **diferencias de trazada**, **Diff vs Ref** con zona de enfoque, visor 3D con **ambos autos en fantasma** y carteles de frenada (`150m / 100m / 50m`).
- **Diagnóstico por curva:** te dice en qué curva pierdes más tiempo, cuántos metros antes o después frenaste, tu velocidad mínima y si tuviste subviraje o sobreviraje.

---

## 3. ¿Qué le puedes decir o preguntar al ingeniero?

Mantén pulsado tu botón del volante (o `F8`), habla natural en español y suelta. También puedes escribirlo o hacer clic desde el botón **`?`** de la radio.

### Combustible y vueltas
- *«¿Cuánto combustible me queda?»*
- *«¿Cuántas vueltas puedo hacer?»*
- *«¿Cuándo recomiendas entrar a boxes?»*

### Estrategia y ahorro (*Lift & Coast*)
- *«¿Cuál es la mejor estrategia?»*
- *«¿Cuánto tengo que ahorrar para no parar?»*
- *«¿Cuántas vueltas aguantan estas gomas?»*
- *«Aplica la estrategia óptima en boxes»*

### Paradas en boxes
- *«Prepara una parada con neumáticos Medium y 35 litros»*
- *«Prepara parada solo combustible 25 litros»*
- *«Confirmo»*
- *«Cancela la parada»*

### Neumáticos, presiones y pista
- *«¿Cómo están los neumáticos?»*
- *«¿Cómo están las presiones?»*
- *«¿Temperatura de pista y grip?»*

### Ritmo, curvas, récords y setup
- *«¿Cómo está mi ritmo?»*
- *«¿En qué curva pierdo más tiempo?»*
- *«¿En qué segmento pierdo más?»*
- *«¿Cuál es mi Mejor Teórico y cuánto potencial tengo?»*
- *«¿Qué setup llevo y cuánto vale?»*

### Estado de carrera
- *«¿Cuál es mi posición?»*
- *«¿Cuánto falta para el final?»*
- *«¿Diferencia con el primero?»* *(AC1 no entrega el gap en segundos por memoria compartida, el ingeniero te lo dice honestamente sin inventarlo)*
- *«Resumen»* / *«Última vuelta»*

### Memoria corta y control de radio
- *«Repíteme el último mensaje»*
- *«¿Y las presiones?»* / *«¿Y cuántas vueltas?»* *(recuerda de qué venían hablando)*
- *«Silencio en radio por 2 vueltas»*
- *«Reactiva la radio»*

### Preguntas abiertas (opcional, con `IA ON`)
Si activas el **Modo IA Local** (descargando el modelo opcional), también puedes hacerle preguntas libres como:
- *«¿Aguanto 5 vueltas más con estas gomas o entro antes?»*
- *«¿En qué debo enfocarme en la próxima vuelta para bajar medio segundo?»*

---

## 4. Tres consejos para sacarle todo el jugo

1. **Haz una tanda corta en práctica con cada compuesto** (al menos 3–5 vueltas limpias sin pisar boxes). Con eso el simulador de **Estrategia** aprende tu ritmo real, tu desgaste por rueda y el *cliff* del neumático.
2. **Usa los comandos cortos en plena pelea:** si necesitas concentración, dile *«Silencio en radio por 2 vueltas»* y volverá solo al cumplirlas.
3. **Personaliza tus frases:** si quieres que el ingeniero use expresiones de tu equipo o liga, puedes editar el archivo `dialogues_es.json` en `%APPDATA%\FDA Race Engineer\config\` y se recarga en caliente sin reiniciar la app.

---

*Uso exclusivo para **FDA (Federación De Automovilismo)**.*
