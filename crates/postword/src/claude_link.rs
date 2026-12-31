//! Opens Claude Desktop with the request filled in, or a web page (`pw_ask::claude` does the work).

pub use pw_ask::claude::{MAX_URL, new_chat, open, open_web};

/// The function that opens links. In tests and screenshots it is replaced with one that opens nothing.
pub type Opener = Box<dyn Fn(&str) -> std::io::Result<()>>;
