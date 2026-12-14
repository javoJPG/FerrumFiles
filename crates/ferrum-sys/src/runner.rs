use ferrum_config::{CustomAction, expand_action_args};
use ferrum_core::{FerrumError, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Launch the user's configured external terminal or auto-detect a common Linux terminal.
pub fn spawn_external_terminal(dir: &Path, configured: &[String]) -> Result<()> {
    if !configured.is_empty()
        && let Some((prog, args)) = expand_action_args(configured, dir, &[])
    {
        Command::new(&prog)
            .args(&args)
            .current_dir(dir)
            .spawn()
            .map_err(|e| FerrumError::System(format!("failed to spawn {prog}: {e}")))?;
        return Ok(());
    }

    let candidates: &[(&str, &[&str])] = &[
        ("kitty", &["--directory"]),
        ("alacritty", &["--working-directory"]),
        ("foot", &["--working-directory"]),
        ("ghostty", &["--working-directory="]),
        ("wezterm", &["start", "--cwd"]),
        ("konsole", &["--workdir"]),
        ("gnome-terminal", &["--working-directory"]),
        ("xterm", &[]),
    ];

    for (bin, flag) in candidates {
        if which_exists(bin) {
            let mut cmd = Command::new(bin);
            cmd.current_dir(dir);
            if *bin == "ghostty" {
                cmd.arg(format!("--working-directory={}", dir.display()));
            } else if !flag.is_empty() {
                cmd.args(*flag);
                cmd.arg(dir);
            }
            cmd.spawn()
                .map_err(|e| FerrumError::System(format!("failed to spawn {bin}: {e}")))?;
            return Ok(());
        }
    }

    Err(FerrumError::System(
        "No se encontró un emulador de terminal instalado; configúralo en config.toml".to_string(),
    ))
}

/// Execute a custom contextual script action safely without shell interpolation.
pub fn spawn_custom_action(action: &CustomAction, cwd: &Path, selected: &[PathBuf]) -> Result<()> {
    let (prog, args) = expand_action_args(&action.command, cwd, selected)
        .ok_or_else(|| FerrumError::Config(format!("acción '{}' sin comando", action.name)))?;
    Command::new(&prog)
        .args(&args)
        .current_dir(cwd)
        .spawn()
        .map_err(|e| FerrumError::System(format!("error al ejecutar '{}': {e}", action.name)))?;
    Ok(())
}

fn which_exists(bin: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| {
        std::env::split_paths(&paths).any(|dir| {
            let candidate = dir.join(bin);
            candidate.is_file()
        })
    })
}
