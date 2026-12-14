use vela_base::{DiagSink, FileId, Interner};
use vela_lexer::Lexer;
use vela_shrubbery::parse;

fn main() {
    let sample = "Point :: data { x: f64, y: f64 }\np := Point.{ x: 1.0, y: 2.0 }\n";
    let interner = Interner::new();
    let mut diags = DiagSink::new();
    let tree = parse(Lexer::new(FileId(0), sample, &interner), &mut diags);
    println!(
        "velac v0.1.0: parsed {} top-level groups ({} errors)",
        tree.top_groups.len(),
        diags.iter().count()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipeline_parses_sample() {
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
        assert!(!diags.has_errors());
        assert_eq!(tree.top_groups.len(), 1);
    }
}
