fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("mcp") => letters::serve_mcp(),
        Some("tend") => letters::tend(),
        _ => letters::start(),
    }
}
