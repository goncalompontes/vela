use vela_base::{DiagSink, FileId, Interner};
use vela_lexer::Lexer;
use vela_macro::enforest;
use vela_shrubbery::parse;

fn main() {
    let sample = "Point :: data { x: f64, y: f64 }\np := Point.{ x: 1.0, y: 2.0 }\n";
    let interner = Interner::new();
    let mut diags = DiagSink::new();
    let tree = parse(Lexer::new(FileId(0), sample, &interner), &mut diags);
    let output = enforest(tree, &interner, &mut diags);
    println!(
        "velac v0.1.0: {} AST items ({} errors)",
        output.unit.items.len(),
        diags.iter().count()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipeline_enforests_sample() {
        let interner = Interner::new();
        let mut diags = DiagSink::new();
        let tree = parse(
            Lexer::new(
                FileId(0),
                "add :: fn(a: i32, b: i32) -> i32 => a + b",
                &interner,
            ),
            &mut diags,
        );
        let output = enforest(tree, &interner, &mut diags);
        assert!(
            !diags.has_errors(),
            "unexpected diags: {:?}",
            diags.into_vec()
        );
        assert_eq!(output.unit.items.len(), 1);
    }
}
