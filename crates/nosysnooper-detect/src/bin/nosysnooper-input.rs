#[cfg(windows)]
fn main() {
    eprintln!("Windows does not need a separate input service.");
}

#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    let path = std::env::var("NOSYSNOOPER_INPUT_SOCKET").unwrap_or_else(|_| nosysnooper_detect::DEFAULT_SOCKET.into());
    nosysnooper_detect::service::run(&path, 0o660)
}
