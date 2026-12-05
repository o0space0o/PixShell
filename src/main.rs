#![cfg_attr(not(test), windows_subsystem = "windows")]

#[cfg(not(all(windows, any(target_arch = "aarch64", target_arch = "x86_64"))))]
compile_error!("PixShell supports ARM64 and x64 Windows.");

mod accessibility;
mod astronomy;
mod camera;
mod cosmos;
mod cpu;
mod deep_sky;
mod encounter;
mod formation;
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

use std::process::ExitCode;

use registry::{EXECUTION_MODES, ExecutionMode, RESOURCES, VERSION};

fn main() -> ExitCode {
    attach_parent_console();
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("PixShell: {message}");
            if let Some(directory) = std::env::var_os("LOCALAPPDATA") {
                let directory = std::path::PathBuf::from(directory).join("PixShell");
                if std::fs::create_dir_all(&directory).is_ok() {
                    let _ = std::fs::write(directory.join("Last error.txt"), &message);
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

fn run() -> Result<(), String> {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let (mode, start_journey) = match arguments.as_slice() {
        [] => (ExecutionMode::Gpu, true),
        [option] if option == "--journey" => (ExecutionMode::Gpu, true),
        [option] if option == "--manual" => (ExecutionMode::Gpu, false),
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
            (mode, tail != ["--manual"])
        }
        [option] if option == "--help" => {
            println!(
                "PixShell {VERSION}\n\nUsage: pixshell [--mode gpu|cpu] [--journey|--manual] | --resources | --version | --export-scene [--surfaces]"
            );
            println!("\nExecution modes");
            for mode in EXECUTION_MODES {
                println!("  {:<4} {}", mode.id, mode.name);
            }
            println!("\nThe default mode is gpu.\n\nControls");
            println!(
                "  W/S forward/back, A/D left/right, E/Q up/down\n  Arrow keys or hold right mouse button to look\n  Z/C roll, Shift accelerate, Ctrl intergalactic travel\n  Ctrl+Shift long-range travel\n  J start or stop the journey, -/= change journey speed\n  F1 guide, F2 navigation, Tab focus, Enter activate\n  Steer or move to take over, Home reset, Esc exit\n  Edit shortcuts in Keys"
            );
            return Ok(());
        }
        [option] if option == "--version" => {
            println!("PixShell {VERSION} ({})", std::env::consts::ARCH);
            return Ok(());
        }
        [option, ..] if option == "--export-scene" => {
            let surfaces = match &arguments[1..] {
                [] => false,
                [option] if option == "--surfaces" => true,
                _ => return Err("Invalid scene export arguments. Use --help.".into()),
            };
            let output = std::io::BufWriter::new(std::io::stdout().lock());
            return sky::Survey::new()
                .export(output, surfaces)
                .map_err(|error| error.to_string());
        }
        [option] if option == "--resources" => {
            println!("PixShell {VERSION}");
            for resource in RESOURCES {
                println!("{}\t{}\t{}", resource.id, resource.kind, resource.owner);
            }
            for mode in EXECUTION_MODES {
                println!("execution/{}\tExecution mode\t{}", mode.id, mode.owner);
            }
            return Ok(());
        }
        _ => return Err("Invalid arguments. Use --help.".into()),
    };

    window::run(mode, start_journey).map_err(|error| format!("{mode:?} execution failed. {error}"))
}
