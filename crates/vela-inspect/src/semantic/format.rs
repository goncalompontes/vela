//! Conservative whole-document source formatter.

pub fn format_source(source: &str) -> Option<String> {
    let mut lines = Vec::new();
    let mut previous_blank = false;
    for raw in source.replace("\r\n", "\n").split('\n') {
        let trimmed = raw.trim_end();
        let mut line = String::with_capacity(trimmed.len());
        let mut in_indent = true;
        for ch in trimmed.chars() {
            if in_indent && ch == '\t' {
                line.push_str("    ");
            } else {
                if ch != ' ' {
                    in_indent = false;
                }
                line.push(ch);
            }
        }
        if line.is_empty() {
            if previous_blank {
                continue;
            }
            previous_blank = true;
        } else {
            previous_blank = false;
        }
        lines.push(line);
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    let mut out = lines.join("\n");
    out.push('\n');
    (out != source).then_some(out)
}
