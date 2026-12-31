//! Exercise the exact desktop dispatcher with Playwright and a temporary
//! state directory. This example is never included in the Tauri application.
#[path = "../src/bridge.rs"]
mod bridge;
use std::io::BufRead;
use std::path::PathBuf;

fn main() {
    let mut args = std::env::args_os().skip(1);
    let dir = PathBuf::from(args.next().unwrap());
    let cli = PathBuf::from(args.next().unwrap());
    let mut library = bridge::Library {
        cli,
        dir: dir.clone(),
        preview: None,
    };
    for line in std::io::stdin().lock().lines() {
        let request = serde_json::from_str(&line.unwrap()).expect("valid desktop request");
        let reply = library.run(&dir, request);
        println!("{}", serde_json::to_string(&reply).unwrap());
    }
}
