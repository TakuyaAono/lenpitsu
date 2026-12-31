//! Lists the status for each AI app, and tries registering and removing.
//!
//! `cargo run -p mcp-connect --example connect -- my-app C:\path\my-app-mcp.exe` … only the status
//! Add `claude-desktop add` (or `remove`) at the end to register in that app (or remove it).

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [name, relay, rest @ ..] = args.as_slice() else {
        eprintln!("usage: connect <name> <server exe> [<client> add|remove]");
        std::process::exit(2);
    };
    let app = mcp_connect::App::new(name.as_str(), relay.as_str());
    let (definitions, errors) = app.definitions();
    for (file, e) in errors {
        eprintln!("{file}: {e}");
    }
    for d in &definitions {
        let done = match rest {
            [id, what] if *id == d.id && what == "add" => Some(app.connect(d)),
            [id, what] if *id == d.id && what == "remove" => Some(app.disconnect(d)),
            _ => None,
        };
        if let Some(Err(e)) = done {
            eprintln!("{}: {e}", d.name);
        }
        println!("{:<16} {:?}", d.id, app.status(d));
    }
}
