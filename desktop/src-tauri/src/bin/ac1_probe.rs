//! Standalone CLI probe verifying external-drive AC1 detection & live Shared Memory structs.

use std::thread;
use std::time::Duration;

use fda_race_engineer_lib::simulators::assetto_corsa::adapter::AssettoCorsaAdapter;
use fda_race_engineer_lib::simulators::assetto_corsa::car_data::auto_detect_ac_install_dir;
use fda_race_engineer_lib::simulators::base::SimulatorAdapter;

fn main() {
    println!("=== FDA Race Engineer — Sonda Assetto Corsa (AC1) ===");
    match auto_detect_ac_install_dir() {
        Some(path) => println!("Instalación AC1 detectada en: {}", path.display()),
        None => println!("Instalación AC1 no detectada automáticamente en discos C:-Z:."),
    }

    let mut adapter = AssettoCorsaAdapter::new();
    if !adapter.connect() {
        println!(
            "Shared Memory de AC1 no está disponible. Abre Assetto Corsa EN PISTA y vuelve a ejecutar ac1-probe.exe."
        );
        std::process::exit(1);
    }

    println!("Conectado a Shared Memory de AC1. Esperando frame activo...");
    for _ in 0..30 {
        if let Some(frame) = adapter.read_frame() {
            println!(
                "{}",
                serde_json::to_string_pretty(&frame).unwrap_or_else(|_| "{}".to_string())
            );
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }

    println!("Shared Memory abierto, pero status=AC_OFF o sin paquetes nuevos.");
    std::process::exit(2);
}
