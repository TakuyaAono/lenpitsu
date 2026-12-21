//! Does the same as the buttons of "Connecting AI", without a window (for checking with real clients).
//!
//! `cargo run -p postword --example connect_clients -- <desktop|code> <add|remove|status> [path of the relay]`
//!
//! Without a relay path, the relay in the build folder (target\debug) is registered. While a client is
//! running the relay, that exe cannot be replaced and builds fail, so pass a copy of the relay in another
//! folder when trying things out.

use postword::clients;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (client, action) = (args.first().map(String::as_str), args.get(1).map(String::as_str));
    let relay = args.get(2).map(std::path::PathBuf::from).or_else(clients::relay_path).expect("中継の場所");
    println!("中継: {}", relay.display());
    match (client, action) {
        (Some("desktop"), Some(a)) => {
            for p in clients::desktop_config_paths() {
                let r = match a {
                    "add" => clients::json_register(&p, &relay),
                    "remove" => clients::json_unregister(&p),
                    _ => Ok(()),
                };
                println!("{}: {:?} → {}", p.display(), r, clients::json_status(&p, &relay).label());
            }
        }
        (Some("code"), Some(a)) => {
            let r = match a {
                "add" => clients::claude_code_register(&relay),
                "remove" => clients::claude_code_unregister(),
                _ => Ok(()),
            };
            println!("Claude Code: {:?} → {}", r, clients::claude_code_status(&relay).label());
        }
        _ => eprintln!("使い方: connect_clients <desktop|code> <add|remove|status>"),
    }
}
