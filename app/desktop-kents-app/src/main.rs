#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! Desktop Kents executable entry point.
//!
//! Release builds on Windows use the GUI subsystem so no console window appears when the app is
//! started; debug builds keep the console for logs and QA output.

use desktop_kents_app::runtime::AppConfig;
use std::path::PathBuf;
use tracing_subscriber::EnvFilter;

fn print_help() {
    println!(
        "Desktop Kents — виртуальный кент на рабочем столе\n\n\
         Использование: desktop-kents-app [ОПЦИИ]\n\n\
         Опции:\n\
           --data-dir <ПУТЬ>      Каталог данных (SQLite, settings.json, plugins.json)\n\
           --plugins-dir <ПУТЬ>   Каталог внешних паков (по умолчанию plugins/)\n\
           --no-audio             Не открывать аудиоустройство\n\
           --seed <ЧИСЛО>         Фиксированное зерно ГСЧ (для отладки)\n\
           --spawn-x <ПИКСЕЛИ>    Начальная позиция персонажа по горизонтали (демо/QA)\n\
           --debug-personality    Подробные трассы выбора действий (диагностика личности)\n\
           --hour <0..24>         Зафиксировать локальный час для распорядка дня (QA)\n\
           -h, --help             Показать эту справку\n\n\
         Переменные окружения:\n\
           DESKTOP_KENTS_DATA_DIR             Каталог данных\n\
           DESKTOP_KENTS_PLUGINS_DIR          Каталог внешних паков\n\
           DESKTOP_KENTS_DEBUG_PERSONALITY=1  Диагностика личности\n\
           RUST_LOG                           Уровень журналирования (по умолчанию info)"
    );
}

fn init_logging() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,wgpu_core=warn,wgpu_hal=warn,naga=warn,winit=warn"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}

fn main() -> anyhow::Result<()> {
    init_logging();
    let mut config = AppConfig::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data-dir" => match args.next() {
                Some(path) => config.data_dir = Some(PathBuf::from(path)),
                None => anyhow::bail!("--data-dir требует путь"),
            },
            "--plugins-dir" => match args.next() {
                Some(path) => config.plugins_dir = Some(PathBuf::from(path)),
                None => anyhow::bail!("--plugins-dir требует путь"),
            },
            "--no-audio" => config.enable_audio = false,
            "--seed" => match args.next().and_then(|v| v.parse::<u64>().ok()) {
                Some(seed) => config.seed = Some(seed),
                None => anyhow::bail!("--seed требует целое число"),
            },
            "--spawn-x" => match args.next().and_then(|v| v.parse::<f32>().ok()) {
                Some(x) if x.is_finite() => config.spawn_x = Some(x),
                _ => anyhow::bail!("--spawn-x требует число"),
            },
            "--debug-personality" => config.debug_personality = true,
            "--hour" => match args.next().and_then(|v| v.parse::<f32>().ok()) {
                Some(h) if h.is_finite() && (0.0..=24.0).contains(&h) => {
                    config.local_hour_override = Some(h);
                }
                _ => anyhow::bail!("--hour требует число от 0 до 24"),
            },
            "-h" | "--help" => {
                print_help();
                return Ok(());
            }
            other => {
                eprintln!("Неизвестный аргумент: {other} (см. --help)");
                std::process::exit(2);
            }
        }
    }
    // Portable mode: when a `data/` directory sits next to the executable or in the working
    // directory (repository checkout), use it unless the user chose another directory.
    if config.data_dir.is_none() && std::env::var(desktop_kents_storage::config::DATA_DIR_ENV).is_err() {
        if let Some(dir) = portable_data_dir() {
            config.data_dir = Some(dir);
        }
    }
    desktop_kents_app::host::run(config)
}

/// `data/` next to the executable, else `data/` in the current working directory.
fn portable_data_dir() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent().map(|p| p.join("data")) {
            if dir.is_dir() {
                return Some(dir);
            }
        }
    }
    let cwd_data = std::env::current_dir().ok().map(|cwd| cwd.join("data"));
    match cwd_data {
        Some(dir) if dir.is_dir() => Some(dir),
        _ => None,
    }
}
