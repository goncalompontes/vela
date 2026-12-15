use std::process::Command;

#[test]
fn builds_and_runs_a_vela_program() {
    let dir = std::env::temp_dir().join(format!("velac-e2e-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("main.vl");
    std::fs::write(
        &source,
        "main :: fn() -> i32 {\n    println(\"velac e2e\")\n    return 42\n}\n",
    )
    .expect("write source");

    let output = Command::new(env!("CARGO_BIN_EXE_velac"))
        .arg("run")
        .arg(&source)
        .output()
        .expect("run velac");
    assert_eq!(
        output.status.code(),
        Some(42),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("velac e2e"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn builds_and_runs_the_standard_library_suite() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    let source = root.join("tests").join("stdlib.vl");
    let output = Command::new(env!("CARGO_BIN_EXE_velac"))
        .arg("run")
        .arg(&source)
        .output()
        .expect("run velac");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("std ok"));
}
