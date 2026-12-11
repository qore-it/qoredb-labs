fn main() -> std::process::ExitCode {
    let code = qoredb_cli::main();
    std::process::ExitCode::from(u8::try_from(code).unwrap_or(1))
}
