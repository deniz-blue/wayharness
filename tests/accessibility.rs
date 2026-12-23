mod common;

use std::{
    io::{Read, read_to_string},
    process::{Child, Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};

use common::{Compositor, installed};
use serde_json::Value;

const DEADLINE: Duration = Duration::from_secs(30);

struct Form {
    zenity: Child,
    compositor: Compositor,
}

impl Drop for Form {
    fn drop(&mut self) {
        self.zenity.kill().ok();
        self.zenity.wait().ok();
    }
}

impl Form {
    fn open() -> Self {
        let compositor = Compositor::start();
        let zenity = Command::new("zenity")
            .args(["--forms", "--title=Form test", "--add-entry=Name"])
            .args(["--add-combo=Colour", "--combo-values=Red|Green|Blue"])
            .env("WAYLAND_DISPLAY", &compositor.name)
            .env("DBUS_SESSION_BUS_ADDRESS", compositor.endpoints["session_bus"].as_str().unwrap())
            .env("GDK_BACKEND", "wayland")
            .env("LC_ALL", "C.UTF-8")
            .env_remove("DISPLAY")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let form = Self { zenity, compositor };
        form.wait_for_first_tree();
        form
    }

    fn wait_for_first_tree(&self) {
        let deadline = Instant::now() + DEADLINE;
        loop {
            let output = self.compositor.try_ctl(&["accessibility-tree", "1"]);
            if output.status.success() {
                return;
            }
            let error = String::from_utf8_lossy(&output.stderr);
            assert!(Instant::now() < deadline, "no accessibility tree: {error}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn tree(&self) -> Value {
        serde_json::from_str(&self.compositor.ctl(&["accessibility-tree", "1"])).unwrap()
    }

    fn path(&self, role: &str, name: &str) -> String {
        node(&self.tree(), role, name)["path"].as_str().unwrap().to_string()
    }

    fn error(&self, args: &[&str]) -> String {
        let output = self.compositor.try_ctl(args);
        assert!(!output.status.success(), "{args:?} succeeded");
        String::from_utf8(output.stderr).unwrap()
    }

    fn submitted_text(&mut self) -> String {
        assert!(exit_status(&mut self.zenity).success());
        read_to_string(self.zenity.stdout.take().unwrap()).unwrap()
    }
}

fn exit_status(process: &mut Child) -> ExitStatus {
    let deadline = Instant::now() + DEADLINE;
    loop {
        if let Some(status) = process.try_wait().unwrap() {
            return status;
        }
        assert!(Instant::now() < deadline, "process {} did not exit", process.id());
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn find<'a>(node: &'a Value, role: &str, name: &str) -> Option<&'a Value> {
    if node["role"] == role && node["name"] == name {
        return Some(node);
    }
    node["children"].as_array()?.iter().find_map(|child| find(child, role, name))
}

fn node<'a>(tree: &'a Value, role: &str, name: &str) -> &'a Value {
    find(tree, role, name).unwrap_or_else(|| panic!("no {role} {name:?} in {tree}"))
}

fn has_state(node: &Value, state: &str) -> bool {
    node["states"].as_array().unwrap().contains(&state.into())
}

#[test]
fn tree_lists_widgets_by_role_and_name() {
    if !installed("zenity") {
        return;
    }
    let form = Form::open();
    let tree = form.tree();
    assert_eq!((&tree["role"], &tree["name"]), (&"dialog".into(), &"Form test".into()));
    assert_eq!(node(&tree, "text", "Name")["text"], "");
    node(&tree, "label", "Colour");
    node(&tree, "combo box", "Colour");
    node(&tree, "button", "Cancel");
    assert_eq!(node(&tree, "button", "OK")["actions"], serde_json::json!(["Click"]));
}

#[test]
fn set_text_fills_the_entry_and_ok_submits_it() {
    if !installed("zenity") {
        return;
    }
    let mut form = Form::open();
    form.compositor.ctl(&["accessibility-set-text", "1", &form.path("text", "Name"), "typed name"]);
    assert_eq!(node(&form.tree(), "text", "Name")["text"], "typed name");
    form.compositor.ctl(&["accessibility-action", "1", &form.path("button", "OK")]);
    assert_eq!(form.submitted_text(), "typed name|Red\n");
}

#[test]
fn open_combo_popup_keeps_answering() {
    if !installed("zenity") {
        return;
    }
    let mut form = Form::open();
    let entry = form.path("text", "Name");
    let ok = form.path("button", "OK");
    form.compositor.ctl(&["accessibility-action", "1", &form.path("toggle button", "Colour"), "Click"]);
    let deadline = Instant::now() + DEADLINE;
    let mut tree = form.tree();
    while find(&tree, "label", "Blue").is_none() {
        assert!(Instant::now() < deadline, "popup did not open: {tree}");
        std::thread::sleep(Duration::from_millis(100));
        tree = form.tree();
    }
    assert!(has_state(node(&tree, "combo box", "Colour"), "expanded"));
    node(&tree, "label", "Green");
    form.compositor.ctl(&["accessibility-set-text", "1", &entry, "after popup"]);
    form.compositor.ctl(&["accessibility-action", "1", &ok]);
    assert_eq!(form.submitted_text(), "after popup|Red\n");
}

#[test]
fn gtk_refuses_accessibility_focus() {
    if !installed("zenity") {
        return;
    }
    let form = Form::open();
    let cancel = form.path("button", "Cancel");
    assert!(form.error(&["accessibility-focus", "1", &cancel]).contains("NotSupported"));
    let tree = form.tree();
    assert!(!has_state(node(&tree, "button", "Cancel"), "focused"));
    assert!(has_state(node(&tree, "text", "Name"), "focused"));
}

#[test]
fn client_that_does_not_answer_times_out() {
    if !installed("zenity") {
        return;
    }
    let form = Form::open();
    let entry = form.path("text", "Name");
    let ok = form.path("button", "OK");
    unsafe { libc::kill(form.zenity.id() as libc::pid_t, libc::SIGSTOP) };
    let calls = [
        &["accessibility-tree", "1"][..],
        &["accessibility-action", "1", &ok],
        &["accessibility-set-text", "1", &entry, "typed"],
        &["accessibility-focus", "1", &entry],
    ]
    .map(|args| {
        Command::new(env!("CARGO_BIN_EXE_wayharness"))
            .args(args)
            .env("WAYHARNESS", &form.compositor.name)
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    });
    for mut call in calls {
        assert!(!exit_status(&mut call).success());
        let mut error = String::new();
        call.stderr.take().unwrap().read_to_string(&mut error).unwrap();
        assert!(error.contains("does not answer on the accessibility bus"), "{error}");
    }
}

#[test]
fn mistakes_name_the_problem() {
    if !installed("zenity") {
        return;
    }
    let form = Form::open();
    let ok = form.path("button", "OK");
    assert!(form.error(&["accessibility-tree", "99"]).contains("no window 99"));
    assert!(form.error(&["accessibility-action", "1", &ok, "Nope"]).contains("has actions"));
    assert!(form.error(&["accessibility-set-text", "1", &ok, "x"]).contains("not editable text"));
    assert!(form.error(&["accessibility-focus", "1", "/missing"]).contains("no node /missing"));
}
