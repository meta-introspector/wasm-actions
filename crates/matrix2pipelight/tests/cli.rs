use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};
use std::thread;

const BINARY: &str = env!("CARGO_BIN_EXE_matrix2pipelight");

const MATRIX: &str = r#"{
  "include": [
    { "name": "build", "system": "x86_64-linux", "attr": "githubActions.checks.x86_64-linux.build" },
    { "name": "build", "system": "aarch64-linux", "attr": "githubActions.checks.aarch64-linux.build" }
  ]
}"#;

fn run(args: &[&str], input: &str) -> std::process::Output {
    let mut child = Command::new(BINARY)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn matrix2pipelight");

    if !input.is_empty() {
        let mut child_stdin = child.stdin.take().expect("stdin");
        let input = input.to_owned();
        thread::spawn(move || {
            let _ = child_stdin.write_all(input.as_bytes());
        });
    }

    child.wait_with_output().expect("wait for matrix2pipelight")
}

#[test]
fn reads_matrix_from_stdin_and_writes_output_file() {
    let temp = tempfile::tempdir().expect("tempdir");
    let output = temp.path().join("pipelight.yml");
    let output = output.to_str().expect("output path is UTF-8");

    let result = run(&["-", "--output", output], MATRIX);

    assert!(
        result.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(result.stdout.is_empty(), "stdout should be empty");

    let yaml =
        fs::read_to_string(temp.path().join("pipelight.yml")).expect("read generated manifest");
    assert!(yaml.contains("build (x86_64-linux)"));
    assert!(yaml.contains("build (aarch64-linux)"));
}

#[test]
fn filters_systems_via_cli() {
    let temp = tempfile::tempdir().expect("tempdir");
    let output = temp.path().join("pipelight.yml");

    let result = run(
        &[
            "--systems",
            "aarch64-linux",
            "-o",
            output.to_str().unwrap(),
            "-",
        ],
        MATRIX,
    );

    assert!(result.status.success());
    let yaml = fs::read_to_string(&output).expect("read generated manifest");
    assert!(yaml.contains("build (aarch64-linux)"));
    assert!(!yaml.contains("x86_64-linux"));
}

#[test]
fn rejects_no_matching_systems() {
    let result = run(&["--systems", "aarch64-darwin", "-"], MATRIX);

    assert!(!result.status.success());
    assert_eq!(result.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("no matrix entries match"),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn supports_help_and_version() {
    let help = run(&["--help"], "");
    assert!(help.status.success());
    assert!(
        String::from_utf8_lossy(&help.stdout).contains("Usage: matrix2pipelight"),
        "stdout: {}",
        String::from_utf8_lossy(&help.stdout)
    );

    let version = run(&["--version"], "");
    assert!(version.status.success());
    assert!(
        String::from_utf8_lossy(&version.stdout).contains("matrix2pipelight"),
        "stdout: {}",
        String::from_utf8_lossy(&version.stdout)
    );
}
