//! Opens Claude Desktop with the request filled in, or a web page (`ask_assistant::claude` does the work).

pub use ask_assistant::claude::{MAX_URL, new_chat, open, open_web};

/// The function that opens links. In tests and screenshots it is replaced with one that opens nothing.
pub type Opener = Box<dyn Fn(&str) -> std::io::Result<()>>;
