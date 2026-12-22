#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if std::env::args().any(|arg| arg == "--mcp") {
        if let Err(err) = sozvon_lib::run_mcp_stdio() {
            eprintln!("sozvon mcp error: {err}");
            std::process::exit(1);
        }
        return;
    }
    sozvon_lib::run()
}
