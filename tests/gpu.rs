mod common;

use std::path::Path;

use common::{Compositor, Screenshot};

const RED: usize = 0;
const GREEN: usize = 1;
const BLUE: usize = 2;

fn has_render_node() -> bool {
    std::fs::read_dir("/dev/dri")
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .any(|entry| entry.file_name().to_string_lossy().starts_with("renderD"))
}

fn installed(tool: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|dir| Path::new(&dir).join(tool).is_file()))
}

fn skipped(tools: &[&str]) -> bool {
    if !has_render_node() {
        eprintln!("skipped: no render node");
        return true;
    }
    let missing = tools.iter().find(|tool| !installed(tool));
    missing.inspect(|tool| eprintln!("skipped: {tool} is not installed")).is_some()
}

fn centre_of(screenshot: &Screenshot, channel: usize) -> Option<(u32, u32)> {
    let positions: Vec<(u32, u32)> = (0..screenshot.height)
        .flat_map(|y| (0..screenshot.width).map(move |x| (x, y)))
        .filter(|(x, y)| {
            let pixel = screenshot.pixel(*x, *y);
            pixel[channel] > 100 && (0..3).all(|other| other == channel || pixel[other] < pixel[channel] / 2)
        })
        .collect();
    let count = u32::try_from(positions.len()).ok().filter(|count| *count > 500)?;
    let (x, y) = positions.iter().fold((0, 0), |sum, position| (sum.0 + position.0, sum.1 + position.1));
    Some((x / count, y / count))
}

fn shows_all_gears(screenshot: &Screenshot) -> bool {
    [RED, GREEN, BLUE].iter().all(|channel| centre_of(screenshot, *channel).is_some())
}

fn assert_gears_upright(screenshot: &Screenshot) {
    let [red, green, blue] = [RED, GREEN, BLUE].map(|channel| centre_of(screenshot, channel).unwrap());
    assert!(blue.1 < red.1, "blue gear {blue:?} should be above red gear {red:?}");
    assert!(red.0 < green.0, "red gear {red:?} should be left of green gear {green:?}");
}

fn colour_count(screenshot: &Screenshot) -> usize {
    screenshot.rgba.chunks_exact(4).collect::<std::collections::HashSet<_>>().len()
}

fn line_with<'a>(log: &'a str, needle: &str) -> &'a str {
    log.lines().find(|line| line.contains(needle)).unwrap_or_else(|| panic!("no {needle:?} in:\n{log}"))
}

fn assert_hardware(device: &str) {
    let lower = device.to_lowercase();
    for software in ["llvmpipe", "lavapipe", "softpipe", "swrast", "type: cpu"] {
        assert!(!lower.contains(software), "software rendering: {device}");
    }
}

#[test]
fn reports_the_gpu_renderer() {
    if skipped(&[]) {
        return;
    }
    for choice in ["gpu", "auto"] {
        let compositor = Compositor::spawn(&["serve", "--renderer", choice], None);
        assert_eq!(compositor.endpoints["renderer"], "gpu");
    }
}

#[test]
fn egl_client_renders_on_the_gpu() {
    if skipped(&["eglinfo", "es2gears_wayland"]) {
        return;
    }
    let mut compositor = Compositor::run_on_gpu("eglinfo -B -p wayland; WAYLAND_DEBUG=client exec es2gears_wayland");
    assert_gears_upright(&compositor.wait_for_screenshot(1, shows_all_gears));
    compositor.ctl(&["resize-window", "1", "640", "480"]);
    let resized = compositor.wait_for_screenshot(1, |s| (s.width, s.height) == (640, 480) && shows_all_gears(s));
    assert_gears_upright(&resized);
    let log = compositor.stop_client();
    assert_hardware(line_with(&log, "OpenGL ES profile renderer"));
    line_with(&log, "zwp_linux_buffer_params_v1");
}

#[test]
fn vulkan_client_renders_on_the_gpu() {
    if skipped(&["vkcube", "stdbuf"]) {
        return;
    }
    let mut compositor = Compositor::run_on_gpu("exec stdbuf -oL vkcube --wsi wayland");
    let screenshot = compositor.wait_for_screenshot(1, |screenshot| colour_count(screenshot) > 100);
    assert_eq!((screenshot.width, screenshot.height), (500, 500));
    assert_hardware(line_with(&compositor.stop_client(), "Selected GPU"));
}
