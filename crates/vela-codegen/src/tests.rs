use std::collections::HashMap;

use vela_base::DiagSink;
use vela_types::check_types;

fn emit(src: &str) -> Result<String, super::CodegenError> {
    let (checked, diagnostics) = check_types(src, &HashMap::new());
    assert!(
        diagnostics.is_empty(),
        "unexpected type diagnostics: {diagnostics:?}"
    );
    let checked = checked.expect("type checking produced no program");
    let mut mir_diags = DiagSink::new();
    let program = vela_mir::build(checked, &mut mir_diags);
    assert!(
        mir_diags.into_vec().is_empty(),
        "unexpected MIR diagnostics"
    );
    super::emit_c(&program)
}

#[test]
fn emits_c_for_main_and_arithmetic() {
    let c = emit("main :: fn() -> i32 => 40 + 2\n").expect("codegen");
    assert!(c.contains("int main(void)"));
    assert!(c.contains("return (int)(vela_fn_0())"));
    assert!(c.contains("+"));
}

#[test]
fn emits_c_for_records_and_enum_matches() {
    let c = emit(
        "\
Point :: data { x: i32, y: i32 }
Color :: data [ Red | Green ]
pick :: fn(c: Color) -> i32 {
    match c {
        Color::Red => return 1,
        Color::Green => return 2,
    }
}
main :: fn() -> i32 {
    p := Point.{ x: 1, y: 2 }
    return pick(Color::Green) + p.x
}
",
    )
    .expect("codegen");
    assert!(c.contains("struct"));
    assert!(c.contains(".tag"));
    assert!(c.contains(".f_"));
}

#[test]
fn emits_c_for_println() {
    let c = emit("main :: fn() { println(\"hello\") }\n").expect("codegen");
    assert!(c.contains("vela_println"));
    assert!(c.contains("vela_str_0"));
}

#[test]
fn compiles_and_runs_generated_c() {
    let c = emit("main :: fn() -> i32 {\n    println(\"vela e2e\")\n    return 42\n}\n")
        .expect("codegen");
    let dir = std::env::temp_dir().join(format!("vela-codegen-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("main.c");
    let binary = dir.join("program");
    std::fs::write(&source, c).expect("write C");
    let status = std::process::Command::new("cc")
        .args(["-std=c11", "-O2", "-o"])
        .arg(&binary)
        .arg(&source)
        .status()
        .expect("cc");
    assert!(status.success(), "cc failed");
    let output = std::process::Command::new(&binary)
        .output()
        .expect("run generated binary");
    assert_eq!(output.status.code(), Some(42));
    assert!(String::from_utf8_lossy(&output.stdout).contains("vela e2e"));
    let _ = std::fs::remove_dir_all(&dir);
}
