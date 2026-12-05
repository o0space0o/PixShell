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

use std::io::{self, Write};
use std::process::ExitCode;

use registry::{EXECUTION_MODES, ExecutionMode, RESOURCES, VERSION};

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
            let mut output = io::stdout().lock();
            writeln!(
                output,
                "PixShell {VERSION}\n\nUsage: pixshell [--mode gpu|cpu] [--journey|--manual] | --resources | --version | --export-scene [--surfaces]"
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
            return Ok(());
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
            sky::Survey::new().export(output, surfaces)?;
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

    window::run(mode, start_journey).map_err(|error| {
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
