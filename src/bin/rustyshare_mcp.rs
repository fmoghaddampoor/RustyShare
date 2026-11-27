fn main() {
    let _log_path = rustyshare::logging::init_session_logger(true);

    if let Err(err) = rustyshare::mcp::run_stdio_server() {
        eprintln!("rustyshare-mcp fatal error: {err}");
        std::process::exit(1);
    }
}