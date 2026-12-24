#[cfg(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "linux",
    target_os = "windows"
))]
fn main() -> anyhow::Result<()> {
    rgine_render::desktop_player::run()
}

#[cfg(not(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "linux",
    target_os = "windows"
)))]
fn main() -> anyhow::Result<()> {
    anyhow::bail!("this desktop player requires iOS, macOS, Linux or Windows")
}
