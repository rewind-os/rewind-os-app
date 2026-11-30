// Release builds are GUI programs: no console window behind the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

fn main() -> ExitCode {
    // Started by the scheduler: clean the scheduled categories with no window, and exit.
    if std::env::args().any(|a| a == rewind_os_engine::schedule::APP_FLAG) {
        let task = rewind_os_engine::Task::new();
        // Through the engine, so the run is kept in the activity record like any other.
        let engine = rewind_os_engine::Engine::new();
        return match engine.run(rewind_os_engine::Request::ScheduleRun, &task) {
            Ok(_) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("Rewind OS: {err}");
                ExitCode::FAILURE
            }
        };
    }
    match rewind_os_ui::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("Rewind OS: {err}");
            ExitCode::FAILURE
        }
    }
}
