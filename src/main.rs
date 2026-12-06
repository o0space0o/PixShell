#![cfg_attr(not(test), windows_subsystem = "windows")]

#[cfg(not(all(windows, any(target_arch = "aarch64", target_arch = "x86_64"))))]
compile_error!("PixShell supports ARM64 and x64 Windows.");

mod accessibility;
mod astronomy;
mod camera;
mod capture;
mod cosmos;
mod cpu;
mod deep_field;
mod deep_sky;
mod encounter;
mod formation;
mod formation_commands;
mod formation_field;
mod formation_projection;
mod formation_studio;
mod galaxy_profile;
mod galaxy_texture;
mod galaxy_volume;
mod gpu;
mod interface;
mod journey;
mod lensing;
mod motion;
mod official;
mod optics;
mod registry;
mod render;
mod shortcuts;
mod sky;
mod window;

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use registry::{EXECUTION_MODES, ExecutionMode, RESOURCES, VERSION};

enum Startup {
    Guide,
    Studio(PathBuf),
    Field(PathBuf),
}

fn main() -> ExitCode {
    attach_parent_console();
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            let _ = writeln!(io::stderr().lock(), "PixShell: {message}");
            if let Some(directory) = std::env::var_os("LOCALAPPDATA") {
                let directory = std::path::PathBuf::from(directory).join("PixShell");
                if std::fs::create_dir_all(&directory).is_ok() {
                    let _ = std::fs::write(directory.join("Last error.txt"), message.to_string());
                }
            }
            ExitCode::FAILURE
        }
    }
}

fn attach_parent_console() {
    use windows::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
    };

    // Keep an inherited pipe for CLI output such as Blender's scene export.
    unsafe {
        if GetStdHandle(STD_OUTPUT_HANDLE).is_err() {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let (universe_seed, arguments) = match arguments.as_slice() {
        [option, seed, rest @ ..] if option == "--universe-seed" => {
            (Some(formation_commands::seed(seed)?), rest)
        }
        all => (None, all),
    };
    let (mode, start_journey, startup) = match arguments {
        [] => (ExecutionMode::Gpu, true, Startup::Guide),
        [option] if option == "--journey" => (ExecutionMode::Gpu, true, Startup::Guide),
        [option] if option == "--manual" => (ExecutionMode::Gpu, false, Startup::Guide),
        [option, path] if option == "--formation-studio" => (
            ExecutionMode::Gpu,
            true,
            Startup::Studio(PathBuf::from(path)),
        ),
        [option, path, tail @ ..]
            if option == "--deep-field"
                && (tail.is_empty() || tail == ["--journey"] || tail == ["--manual"]) =>
        {
            (
                ExecutionMode::Gpu,
                tail == ["--journey"],
                Startup::Field(PathBuf::from(path)),
            )
        }
        [option, mode, tail @ ..]
            if option == "--mode"
                && (tail.is_empty() || tail == ["--journey"] || tail == ["--manual"]) =>
        {
            let mode = mode
                .to_str()
                .and_then(ExecutionMode::from_id)
                .ok_or_else(|| {
                    format!(
                        "Unknown execution mode '{}'. Use --help.",
                        mode.to_string_lossy()
                    )
                })?;
            (mode, tail != ["--manual"], Startup::Guide)
        }
        [option] if option == "--help" => {
            let mut output = io::stdout().lock();
            writeln!(
                output,
                "PixShell {VERSION}\n\nUsage: pixshell [--mode gpu|cpu] [--journey|--manual] | --resources | --version | --export-scene [--surfaces] | --validate-deep-field FILE"
            )?;
            writeln!(output, "\nExecution modes")?;
            for mode in EXECUTION_MODES {
                writeln!(output, "  {:<4} {}", mode.id, mode.name)?;
            }
            writeln!(output, "\nThe default mode is gpu.\n\nControls")?;
            writeln!(
                output,
                "  W/S forward/back, A/D left/right, E/Q up/down\n  Arrow keys or hold right mouse button to look\n  Z/C roll, Shift accelerate, Ctrl intergalactic travel\n  Ctrl+Shift long-range travel\n  J start or stop the journey, -/= change journey speed\n  F1 guide, F2 navigation, Tab focus, Enter activate\n  Steer or move to take over, Home reset, Esc exit\n  Controls opens Keyboard and Mouse\n  Display adjusts interface scale and shows frame details"
            )?;
            writeln!(
                output,
                "\nUse --formation-studio FILE to open a deep field or inspection in PixShell."
            )?;
            writeln!(
                output,
                "Use --deep-field FILE [--journey|--manual] to fly a saved library."
            )?;
            writeln!(
                output,
                "Use --formations help for headless Formation studio commands."
            )?;
            writeln!(
                output,
                "Ctrl+F8 saves a native PNG screenshot. Open Capture from the main menu for MP4 export."
            )?;
            writeln!(
                output,
                "Use --universe-seed HEX_SEED before --deep-field, --mode, or --manual to replay a seeded universe."
            )?;
            return Ok(());
        }
        [option, commands @ ..] if option == "--formations" => {
            return formation_commands::run(commands);
        }
        [option] if option == "--version" => {
            writeln!(
                io::stdout().lock(),
                "PixShell {VERSION} ({})",
                std::env::consts::ARCH
            )?;
            return Ok(());
        }
        [option, ..] if option == "--export-scene" => {
            let surfaces = match &arguments[1..] {
                [] => false,
                [option] if option == "--surfaces" => true,
                _ => return Err("Invalid scene export arguments. Use --help.".into()),
            };
            let output = std::io::BufWriter::new(std::io::stdout().lock());
            let scene = universe_seed.map_or_else(sky::Survey::new, sky::Survey::seeded);
            scene.export(output, surfaces)?;
            return Ok(());
        }
        [option, path] if option == "--validate-deep-field" => {
            let library = pixshell_formation::DeepField::load(path)?;
            writeln!(
                io::stdout().lock(),
                "{}\t{} formations",
                library.name,
                library.formations.len()
            )?;
            return Ok(());
        }
        [option] if option == "--resources" => {
            let mut output = io::stdout().lock();
            writeln!(output, "PixShell {VERSION}")?;
            for resource in RESOURCES {
                writeln!(
                    output,
                    "{}\t{}\t{}",
                    resource.id, resource.kind, resource.owner
                )?;
            }
            for mode in EXECUTION_MODES {
                writeln!(
                    output,
                    "execution/{}\tExecution mode\t{}",
                    mode.id, mode.owner
                )?;
            }
            return Ok(());
        }
        _ => return Err("Invalid arguments. Use --help.".into()),
    };

    let seed = universe_seed.unwrap_or_else(sky::universe_seed);
    let mut studio = formation_studio::Studio::for_universe(seed);
    let start_panel = match &startup {
        Startup::Guide => None,
        Startup::Studio(_) => Some(interface::UiAction::OpenStudio),
        Startup::Field(_) => Some(interface::UiAction::Flight),
    };
    let mut initial_field = None;
    let loaded = match startup {
        Startup::Guide => deep_field::opening_library().map(|field| initial_field = Some(field)),
        Startup::Studio(path) => studio.open_path(path),
        Startup::Field(path) => studio
            .open_library(path)
            .map(|field| initial_field = Some(field)),
    };
    loaded.map_err(|message| {
        show_window_error(&message);
        message
    })?;
    window::run(
        mode,
        start_journey,
        seed,
        studio,
        start_panel,
        initial_field,
    )
    .map_err(|error| {
        let message = format!("{mode:?} execution failed. {error}");
        show_window_error(&message);
        message.into()
    })
}

fn show_window_error(message: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    use windows::core::{PCWSTR, w};

    let text: Vec<_> = message.encode_utf16().chain([0]).collect();
    // The UTF-16 message lives until the modal dialog returns.
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(text.as_ptr()),
            w!("PixShell"),
            MB_OK | MB_ICONERROR,
        );
    }
}
