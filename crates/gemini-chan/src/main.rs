//! `gemini-chan`: command-line entry point of the Rust companion.
//!
//! P1 adds `extract-frames` (WP-G). Until then this binary only reports its version.

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("--version") => {
            println!("gemini-chan {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some(other) => anyhow::bail!("unknown command: {other}"),
    }
}
