fn main() {
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        return letters::serve_mcp();
    }
    letters::start();
}
