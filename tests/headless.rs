use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pomeveil"))
        .args(args)
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env("GDK_BACKEND", "no-screen")
        .env(
            "DBUS_SYSTEM_BUS_ADDRESS",
            "unix:path=/nonexistent/pomeveil-test-bus",
        )
        .output()
        .unwrap()
}

#[test]
fn help_and_errors_are_display_independent() {
    for flag in ["--help", "--version"] {
        let o = run(&[flag]);
        assert!(o.status.success() && !o.stdout.is_empty());
    }
    for args in [
        &["--action", "quit"][..],
        &["--headless", "watch", "--count", "0"],
        &["--headless", "battery", "--interval", "2"],
    ] {
        assert_eq!(run(args).status.code(), Some(2));
    }
}
#[test]
fn missing_bus_is_a_machine_readable_failure() {
    for mode in ["watch", "alerts", "status", "battery"] {
        let mut args = vec!["--headless", mode, "--source", "bluetooth", "--json"];
        if matches!(mode, "watch" | "alerts") {
            args.extend(["--count", "1"]);
        }
        let o = run(&args);
        assert_eq!(o.status.code(), Some(1));
        let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
        assert_eq!(v["scan"], 1);
        let sources = v["sources"].as_array().unwrap();
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0]["source"], "Bluetooth");
        assert!(sources[0]["error"].is_string());
    }
}
