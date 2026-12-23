mod common;

use std::{path::PathBuf, process::Command};

use common::Compositor;

fn runtime_dir() -> PathBuf {
    std::env::var("XDG_RUNTIME_DIR").unwrap().into()
}

#[test]
fn serve_without_a_name_picks_free_displays() {
    let first = Compositor::spawn(&["serve"], None);
    let second = Compositor::spawn(&["serve"], None);
    assert!(first.name.starts_with("wayharness-"));
    assert!(second.name.starts_with("wayharness-"));
    assert_ne!(first.name, second.name);
    assert!(runtime_dir().join(&first.name).exists());
    assert!(runtime_dir().join(format!("{}.ctl", first.name)).exists());
    assert_eq!(first.ctl(&["list"]), "[]\n");
}

#[test]
fn serve_reports_the_cpu_renderer() {
    let compositor = Compositor::spawn(&["serve", "--renderer", "cpu"], None);
    assert_eq!(compositor.endpoints["renderer"], "cpu");
}

#[test]
fn display_flag_names_the_server() {
    let name = format!("wh-test-flag-{}", std::process::id());
    let compositor = Compositor::spawn(&["--display", &name, "serve"], None);
    assert_eq!(compositor.name, name);
}

fn run_command(args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_wayharness"));
    command.arg("run").args(args).env_remove("WAYHARNESS").env_remove("WAYLAND_DISPLAY");
    command
}

fn run(args: &[&str]) -> std::process::Output {
    run_command(args).output().unwrap()
}

#[test]
fn run_sets_display_and_cleans_up() {
    let private_dir = std::env::temp_dir().join(format!("wh-test-run-{}", std::process::id()));
    std::fs::create_dir(&private_dir).unwrap();
    let output = run_command(&["--", "sh", "-c", "printf %s \"$WAYLAND_DISPLAY\""])
        .env("XDG_RUNTIME_DIR", &private_dir)
        .output()
        .unwrap();
    assert!(output.status.success());
    let display = String::from_utf8(output.stdout).unwrap();
    assert!(display.starts_with("wayharness-"), "{display}");
    std::fs::remove_dir(&private_dir).expect("run left files in its runtime directory");
}

#[test]
fn run_gives_the_command_a_private_session_bus() {
    let output = run(&["--", "sh", "-c", "printf '%s %s' \"$WAYLAND_DISPLAY\" \"$DBUS_SESSION_BUS_ADDRESS\""]);
    let text = String::from_utf8(output.stdout).unwrap();
    let (display, bus) = text.split_once(' ').unwrap();
    assert_eq!(bus, format!("unix:path={}/{display}.d/bus", runtime_dir().display()));
}

#[test]
fn run_lets_the_command_use_the_server() {
    let output = run(&["--", env!("CARGO_BIN_EXE_wayharness"), "list"]);
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "[]\n");
}

#[test]
fn run_returns_the_exit_status() {
    assert_eq!(run(&["--", "sh", "-c", "exit 3"]).status.code(), Some(3));
}
