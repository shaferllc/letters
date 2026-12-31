fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("mcp") => letters::serve_mcp(),
        Some("tend") => letters::tend(),
        Some("link") => std::process::exit(i32::from(!letters::link(&std::env::args().nth(2).unwrap_or_default()))),
        Some("open" | "list" | "senders" | "read" | "archive" | "back" | "draft" | "help" | "--help") => {
            let args: Vec<String> = std::env::args().skip(1).collect();
            std::process::exit(i32::from(!letters::terminal(&args)));
        }
        Some("practice") => letters::practice(),
        _ => letters::start(),
    }
}
