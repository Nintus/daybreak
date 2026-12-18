#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod accounts;
mod app;
mod demo;
mod discovery;
mod editor;
mod network;
mod platform;
mod store;
mod theme;
mod tray;
mod ui;

use app::{Boot, Daymark};
use store::Profile;
use windows_reactor::App;

fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let measure = args.iter().any(|s| {
        s == "--benchmark"
            || s == "--profile-idle"
            || s == "--profile-turns"
            || s == "--profile-window"
    });
    let check = measure || args.iter().any(|s| s == "--smoke");
    let demo = check || args.iter().any(|s| s == "--test-calendar");
    let (profile, _lock) = if check {
        Profile::at(
            std::env::temp_dir().join(format!("daymark-ui-check-{}", uuid::Uuid::new_v4())),
            true,
        )?
    } else {
        match Profile::open(demo) {
            Err(store::ALREADY_OPEN) if tray::activate_existing(demo) => return Ok(()),
            result => result?,
        }
    };
    let start = Boot::load(&profile, check, measure)?;
    let result = App::run_component::<Daymark>(start).map_err(|e| {
        format!("Daymark couldn’t start WinUI 3. Check Windows App Runtime 2.6.4 or newer.\n{e}")
    });
    drop(_lock);
    if check {
        let finished = profile.root.join("completed").is_file();
        let _ = std::fs::remove_dir_all(&profile.root);
        if result.is_ok() && !finished {
            return Err("Daymark’s window test ended early.".into());
        }
    }
    result
}
fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        if !std::env::args().any(|s| {
            matches!(
                s.as_str(),
                "--smoke"
                    | "--benchmark"
                    | "--profile-idle"
                    | "--profile-turns"
                    | "--profile-window"
            )
        }) {
            platform::report_error(&error);
        }
        std::process::exit(1);
    }
}
