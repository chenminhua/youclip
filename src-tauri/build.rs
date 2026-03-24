use std::{
    env,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn resolve_yt_dlp_from_command(command: &[&str]) -> Option<PathBuf> {
    let (program, args) = command.split_first()?;
    let output = Command::new(program).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }

    let resolved = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if resolved.is_empty() {
        return None;
    }

    let path = PathBuf::from(resolved);
    if path.is_file() {
        Some(path)
    } else {
        None
    }
}

fn resolve_yt_dlp_path() -> Option<PathBuf> {
    if let Some(explicit_path) = env::var_os("YT_DLP_PATH") {
        let path = PathBuf::from(explicit_path);
        if path.is_file() {
            return Some(path);
        }
    }

    if let Some(path) = resolve_yt_dlp_from_command(&["/bin/zsh", "-lc", "pyenv which yt-dlp"]) {
        return Some(path);
    }

    if let Some(path) = resolve_yt_dlp_from_command(&["/bin/zsh", "-lc", "command -v yt-dlp"]) {
        return Some(path);
    }

    None
}

#[cfg(unix)]
fn ensure_executable(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let mut permissions = fs::metadata(path)?.permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(path, permissions)
}

#[cfg(not(unix))]
fn ensure_executable(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

fn copy_bundled_yt_dlp() {
    println!("cargo:rerun-if-env-changed=YT_DLP_PATH");

    let source = resolve_yt_dlp_path().unwrap_or_else(|| {
        panic!("Unable to locate yt-dlp. Set YT_DLP_PATH or install yt-dlp before building.")
    });

    println!("cargo:rerun-if-changed={}", source.display());

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("missing manifest dir"));
    let resources_dir = manifest_dir.join("resources");
    let target_path = resources_dir.join("yt-dlp");

    fs::create_dir_all(&resources_dir).expect("failed to create resources directory");
    fs::copy(&source, &target_path).expect("failed to copy yt-dlp into bundle resources");
    ensure_executable(&target_path).expect("failed to mark bundled yt-dlp executable");
}

fn main() {
    copy_bundled_yt_dlp();
    tauri_build::build()
}
