mod app;
mod config;
mod editor;
mod frame_timer;
mod history;
mod overlay;
mod panel;
mod platform;
mod validation;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const RELEASE_NAME: &str = "Smooth UI";

fn release_label() -> String {
    let version = VERSION.strip_suffix(".0").unwrap_or(VERSION);
    format!("{version} - {RELEASE_NAME}")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if matches!(args.as_slice(), [arg] if matches!(arg.as_str(), "--version" | "-V")) {
        println!("Deskframe {VERSION} - {RELEASE_NAME}");
        return Ok(());
    }
    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .try_init();
    platform::dpi_awareness()?;
    if args.iter().any(|a| a == "--bench-smooth") {
        return validation::benchmark_smooth();
    }
    if args.iter().any(|a| a == "--fixture") {
        return Ok(validation::fixture()?);
    }
    if args.iter().any(|a| a == "--validate-notepad") {
        return validation::notepad();
    }
    if args.iter().any(|a| a == "--validate" || a == "--bench") {
        return validation::validate(args.iter().any(|a| a == "--bench"));
    }
    if !args.iter().any(|a| a == "--list") {
        if args
            .iter()
            .any(|a| !matches!(a.as_str(), "--edit" | "--panel"))
        {
            return Err("usage: deskframe [--edit] [--panel] | --version | --list | --validate | --validate-notepad | --bench | --bench-smooth".into());
        }
        let mut console_processes = [0; 2];
        use windows_sys::Win32::System::Console::{FreeConsole, GetConsoleProcessList};
        // SAFETY: The process ID buffer is sized as reported. Only detach a console owned by this application.
        unsafe {
            if GetConsoleProcessList(console_processes.as_mut_ptr(), 2) == 1 {
                FreeConsole();
            }
        }
        let result = app::run(
            args.iter().any(|a| a == "--edit"),
            args.iter().any(|a| a == "--panel"),
        );
        if let Err(error) = result {
            use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
            let message: Vec<_> = error.to_string().encode_utf16().chain([0]).collect();
            // SAFETY: Strings live through the synchronous dialog call and are NUL-terminated.
            unsafe {
                MessageBoxW(
                    std::ptr::null_mut(),
                    message.as_ptr(),
                    windows_sys::w!("Deskframe"),
                    MB_ICONERROR,
                )
            };
            return Err(error.into());
        }
        return Ok(());
    }
    for monitor in platform::monitors() {
        println!(
            "{} {:?} {:?} · {} Hz",
            monitor.name, monitor.work, monitor.bounds, monitor.refresh_hz
        );
    }
    for w in platform::windows() {
        println!(
            "{:#x} | {} | {} | {:?} | {:?} | {} DPI | resize={} max={} topmost={}",
            w.id.hwnd, w.title, w.exe, w.rect, w.outer, w.dpi, w.resizable, w.maximized, w.topmost
        );
    }
    Ok(())
}
