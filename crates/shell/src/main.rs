#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod acts;
mod app;
mod area;
mod notes;
mod clicks;
mod clips;
mod colour;
mod discord;
mod drop;
mod drops;
mod guard;
mod helper;
mod history;
mod icons;
mod input;
mod install;
mod jobs;
mod layout;
mod moving;
mod overlay;
mod pick;
mod pointer;
mod render;
mod search;
mod skin;
mod state;
mod surface;
mod take;
mod tile;
mod ui;
mod uia;
mod update;
mod views;
mod win;

use smooth_platform::{taskbar, util};
use std::time::{Duration, Instant};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::UI::HiDpi::*;

const HELP: &str = "smooth [option]
  (nothing)     start, or open the settings of the running copy
  --try         start beside the Windows taskbar: nothing is hidden, no keys are taken
  --quit        end the running copy
  --restore     bring the Windows taskbar back
  --install     copy to your programs, with a shortcut
  --uninstall   remove that copy
  --version";

/// How long to wait for Explorer where there is nothing else to do.
const PATIENCE: Duration = Duration::from_secs(2);

const DISCORD: &str = "com.squirrel.Discord.Discord";

fn official_discord(id: &str, program: &str, name: &str) -> bool {
    let id = id.to_ascii_lowercase();
    let exe = program.rsplit('\\').next().unwrap_or("").to_ascii_lowercase();
    id == "com.discord.libdiscord" || id.starts_with("com.squirrel.discord")
        || matches!(exe.as_str(), "discord.exe" | "discorddevelopment.exe" | "discordcanary.exe" | "discordptb.exe")
        || (id.is_empty() && matches!(name, "Discord" | "Discord Development"))
}

#[test]
fn discord_notifications_only() {
    assert!(official_discord("com.discord.libdiscord", "DiscordDevelopment.exe", "Discord"));
    assert!(official_discord("com.squirrel.DiscordCanary.DiscordCanary", "", ""));
    assert!(!official_discord("Browser", "chrome.exe", "Discord"));
}

fn first_settings() -> smooth_core::config::Config {
    smooth_core::config::Config::parse(include_str!("layout-default.toml"))
}

#[test]
fn the_first_settings_are_clean() {
    let c = first_settings();
    // Whose Windows it is decides, and the first window offers both.
    assert!(c.general.language == smooth_core::config::Lang::Auto);
    assert_eq!(c.bar.scale, 0.95);
    assert_eq!(c.bar.gap, 8.0);
    assert_eq!(c.bar.order[0], smooth_core::config::Island::Disk);
    assert!(c.bar.pins.is_none() && c.bar.start_pins.is_none() && c.bar.tray_pins.is_empty());
    assert!(c.bar.folder.is_empty() && c.general.name.is_empty() && c.feeds.github.is_empty());
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map_or("", |s| s.as_str());
    let first = arg(0);
    if first.starts_with("--helper") {
        use smooth_platform::helper as worker;
        let result = match (first, args.len()) {
            ("--helper", 3) => worker::serve(arg(1).parse().unwrap_or(0), arg(2)),
            ("--helper-setup", 3) => worker::setup(arg(1), arg(2)),
            ("--helper-remove", 2) => worker::remove(arg(1)),
            _ => std::process::exit(1),
        };
        std::process::exit(if result.is_ok() { 0 } else { 1 });
    }
    if matches!(first, "--render" | "--help" | "-h" | "/?" | "--version") {
        // A program without a console can still write to the one it was started from.
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
    let end = |r: windows::core::Result<()>| {
        if let Err(e) = r {
            install::failed(&e);
            std::process::exit(1);
        }
    };
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    smooth_core::i18n::set_russian(util::system_look().russian);
    match first {
        "" if install::is_setup() => end(install::setup()),
        "" | "--try" | install::AT_LOGON => run(first),
        "--render" => {
            if let Err(e) = render::run(&args[1..]) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        "--guard" => guard::detach(arg(1).parse().unwrap_or(0)),
        "--watch" => guard::watch(arg(1).parse().unwrap_or(0)),
        taskbar::PLACE => taskbar::place(&args[1..]),
        "--handover" => update::hand_over(arg(1).parse().unwrap_or(0), arg(2), &args[3.min(args.len())..]),
        "--restore" => taskbar::restore(),
        "--quit" => {
            // Come back only when it is gone, so that whatever follows can start a new one.
            if let Some(pid) = win::call(win::Call::Quit) {
                guard::ended(pid, Duration::from_secs(10));
            }
        }
        "--reload" => reload(),
        "--install" => end(install::install()),
        "--uninstall" => end(install::uninstall()),
        "--claude-statusline" => install::claude_line(),
        "--version" => println!("{} {}", smooth_core::APP, env!("CARGO_PKG_VERSION")),
        "--help" | "-h" | "/?" => println!("{HELP}"),
        other => {
            eprintln!("unknown option: {other}\n{HELP}");
            std::process::exit(2);
        }
    }
}

/// Where a computer that builds the bar for itself leaves it: set SMOOTH_BUILD to that path while building.
const BUILD: Option<&str> = option_env!("SMOOTH_BUILD");

/// Ends the running bar, takes the newer build if there is one, and starts again.
fn reload() {
    if let Some(pid) = win::call(win::Call::Quit) {
        guard::ended(pid, Duration::from_secs(10));
    }
    // Its guard needs a moment to give the taskbar back.
    std::thread::sleep(Duration::from_secs(2));
    let Ok(exe) = std::env::current_exe() else { return };
    if let Some(build) = BUILD.filter(|b| std::fs::read(b).is_ok_and(|new| std::fs::read(&exe).is_ok_and(|old| old != new))) {
        // A running program can be renamed but not overwritten; the one before is kept.
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let name = exe.file_stem().map_or("smooth".into(), |n| n.to_string_lossy());
        let old = exe.with_file_name(format!("{name}-old-{stamp}.exe"));
        if std::fs::rename(&exe, &old).is_ok() && std::fs::copy(build, &exe).is_err() {
            let _ = std::fs::rename(&old, &exe);
        }
    }
    let _ = std::process::Command::new(&exe).spawn();
}

fn run(first: &str) {
    let trial = first == "--try";
    let since = Instant::now();
    while !guard::alone() {
        // Two entries can start it with Windows: the second one leaves the first alone.
        if first == install::AT_LOGON { return; }
        // The other copy may be about to end. Then this one takes its place.
        match win::call(win::Call::Show) {
            Some(pid) if !guard::ended(pid, Duration::from_millis(1500)) => return,
            _ if since.elapsed() > Duration::from_secs(5) => return,
            _ => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    let var = |k: &str| std::env::var(k).ok();
    let hands_off = var("SMOOTH_TEST").is_some();
    if !hands_off {
        pointer::start();
    }
    let cfg_path = util::data_dir().join("config.toml");
    // A brand-new profile with no config.toml opens in safe "Try first" mode beside the Windows taskbar.
    // Existing users updating already have config.toml, so they never see the trial prompt.
    let first_launch = app::is_first_launch(&cfg_path, trial, hands_off);
    let trial = trial || first_launch;
    let screens = var("SMOOTH_SCREEN").map_or(0, |s| s.split(',').filter_map(|n| n.trim().parse::<u32>().ok()).filter(|n| *n < 32).fold(0, |bits, n| bits | 1 << n));
    let how = app::Run { trial, first_launch, hands_off, screens };
    if !trial {
        // A copy that did not end properly may have left the taskbar hidden.
        taskbar::give_back(PATIENCE);
        guard::start();
        if !hands_off {
            install::renew_autostart();
        }
    }
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        pointer::emergency_release();
        // A panic payload can contain a notification or clipboard text.
        let at = p.location().map(|loc| loc.to_string()).unwrap_or_default();
        guard::record(std::process::id(), &format!("Panic at {at}\n{}", std::backtrace::Backtrace::force_capture()));
        before(p);
    }));
    match std::panic::catch_unwind(|| app::start(how)) {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            guard::record(std::process::id(), &format!("Shell error HRESULT 0x{:08X}", e.code().0));
            taskbar::give_back(PATIENCE);
            install::failed(&e);
            std::process::exit(1);
        }
        Err(_) => {
            taskbar::give_back(PATIENCE);
            std::process::exit(guard::PANIC as i32);
        }
    }
}
