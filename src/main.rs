//! Agenttop: a live desktop monitor for local AI coding agents.
//!
//! `agenttop` opens the window. `agenttop --once` prints one JSON snapshot and exits.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod sampler;
mod ui;

fn main() {
    if std::env::args().any(|a| a == "--once") {
        let mut s = sampler::Sampler::new();
        let frame = s.sample();
        println!("{}", serde_json::to_string(&frame).unwrap_or_default());
        return;
    }
    ui::run();
}
