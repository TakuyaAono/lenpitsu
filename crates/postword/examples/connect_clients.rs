//! Does the same as the buttons of "Connecting AI", without a window (for checking with real clients).
//!
//! `cargo run -p postword --example connect_clients -- [<client> <add|remove|status>] [path of the relay]`
//!
//! The client is the name of a definition file (`codex`, `lm-studio` and so on). Without arguments, the state
//! of all of them is printed. Without a relay path, the relay in the build folder (target\debug) is
//! registered. While a client is running the relay, that exe cannot be replaced and builds fail, so pass a
//! copy of the relay in another folder when trying things out.

use postword::clients::{self, def};

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let relay = args.get(2).map(std::path::PathBuf::from).or_else(clients::relay_path).expect("中継の場所");
    println!("中継: {}", relay.display());
    let (defs, errors) = def::load(def::user_dir().as_deref());
    for (file, e) in errors {
        eprintln!("{file}: {e}");
    }
    let (mut ok, mut found) = (true, false);
    for d in defs.iter().filter(|d| args.first().is_none_or(|a| *a == d.id)) {
        found = true;
        let r = match args.get(1).map(String::as_str) {
            Some("add") => clients::register(d, &relay),
            Some("remove") => clients::unregister(d, &relay),
            _ => Ok(()),
        };
        ok &= r.is_ok();
        println!("{}: {r:?} → {}", d.id, clients::status(d, &relay).label());
        for p in d.config_files(&def::system_env) {
            println!("    {}", p.display());
        }
    }
    if !found {
        eprintln!("使い方: connect_clients [<クライアント> <add|remove|status>] [中継のパス]");
    }
    if ok && found { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE }
}
