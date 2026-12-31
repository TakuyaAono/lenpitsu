//! Opens Claude Desktop with the request filled in.
//!
//! `cargo run -p ask-assistant --example claude -- "Please proofread the open note"`

use ask_assistant::claude;

fn main() -> std::io::Result<()> {
    let prompt = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    let url = claude::new_chat(&prompt);
    if prompt.is_empty() || url.len() > claude::MAX_URL {
        eprintln!("依頼の文を、長すぎない範囲で付けてください");
        return Ok(());
    }
    claude::open(&url)
}
