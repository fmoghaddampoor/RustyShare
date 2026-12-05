fn main() {
    if let Some(origin) = std::env::args().nth(1).filter(|argument| argument.starts_with("chrome-extension://")) {
        if let Err(err) = rustyshare::browser::run_native_host(&origin) {
            eprintln!("RustyShare browser host: {err}");
            std::process::exit(1);
        }
        return;
    }
    let _log_path = rustyshare::logging::init_session_logger(true);

    if let Err(err) = rustyshare::mcp::run_stdio_server() {
        eprintln!("rustyshare-mcp fatal error: {err}");
        std::process::exit(1);
    }
}
