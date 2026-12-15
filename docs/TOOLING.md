# Vela Compiler Tooling & Playground

Vela ships with an inspection crate (`vela-inspect`) and a `velac` CLI so the
front-end can be explored directly while the language is under construction.

## CLI

`velac` runs the full front-end pipeline (lexer → Shrubbery tree → enforested
AST → typed program → monomorphized MIR) and can dump any stage. Diagnostics
always go to stderr so JSON and DOT output remain clean on stdout. Use `-` as the
file name to read from stdin.

```bash
cargo run -p velac -- check program.vl
cargo run -p velac -- tokens program.vl            # table of token kinds/spans
cargo run -p velac -- tokens --json program.vl
cargo run -p velac -- shrub program.vl             # indented Shrubbery tree
cargo run -p velac -- shrub --json program.vl
cargo run -p velac -- shrub --dot program.vl | dot -Tsvg > shrub.svg
cargo run -p velac -- ast program.vl               # indented AST with expr IDs
cargo run -p velac -- ast --json program.vl
cargo run -p velac -- ast --dot program.vl | dot -Tsvg > ast.svg
cargo run -p velac -- mir program.vl               # MIR CFG, loans, origins
cargo run -p velac -- mir --json program.vl
cargo run -p velac -- mir --dot program.vl | dot -Tsvg > mir.svg
cargo run -p velac -- build program.vl -o app     # emit C11 and invoke cc
cargo run -p velac -- run program.vl              # build and execute
```

`velac program.vl` is shorthand for `velac check program.vl`.

The text AST dump includes node IDs (`e0`, `e1`, …), source spans, resolved
operator/type/pattern names, and variable-binding annotations (for example
`Ident a -> binding #0`), which makes macro hygiene and scope resolution easy to
follow by hand.

`--dot` emits Graphviz DOT for AST, Shrubbery, or MIR control-flow graphs,
suitable for `dot -Tsvg`/`dot -Tpng` or any Graphviz viewer.

The MIR text dump shows monomorphized bodies, typed locals and projections,
statements/terminators, and the loans, origins, and subset constraints computed
by the borrow checker. MIR diagnostics (initialization, moves, drops, `@linear`,
`!Move`, and borrow conflicts) appear alongside lexer/parser/type diagnostics in
`velac check`, the LSP, and the playground.

`build` currently emits C11 from MIR and invokes the system `cc`; `run` compiles
to a temporary executable and forwards the process exit code. The QBE backend is
planned behind the same `Backend` trait.

## Interactive Playground

```bash
cargo run -p velac -- playground [program.vl] [--port 7878]
```

This starts a local server bound to `127.0.0.1` and prints its URL. The page is
a self-contained, dependency-free editor + inspector without any CDN calls:

- **Live analysis** — edits trigger a debounced `POST /api/analyze` request and
  refresh all stages.
- **Syntax-highlighted editor** — the editor overlays semantic highlighting
  produced by the same engine that powers `vela-lsp` (keywords, types,
  functions, macros, variables, properties, enum members, literals, operators,
  and comments).
- **AST / Shrubbery trees** — collapsible node tree with colored kind badges,
  labels, and line:column spans. Macro-expanded nodes point at their call
  site while argument syntax keeps its original source spans.
- **Two-way source sync** — clicking a node selects its span in the editor;
  clicking in the source highlights the smallest AST/Shrubbery node containing
  the cursor and expands its ancestors.
- **Tokens tab** — lexer tokens with kind, text, line:column, and byte span
  (clicking a row selects the span).
- **Bindings tab** — runtime variable bindings, scope sets, and source spans for
  inspecting Sets-of-Scopes hygiene.
- **Diagnostics panel** — errors from lexer, Shrubbery parser, and macro
  enforestation; clicking a diagnostic jumps to its source range.
- **Graph & JSON tabs** — an interactive SVG rendering of the AST or Shrubbery
  tree (toggle `slots`, zoom/fit, click a node to select its span), plus a
  collapsible **Graphviz DOT export** with copy-to-clipboard. The JSON tab
  exposes the full analysis payload.
- **Samples** — built-in example programs, including an intentional error
  recovery sample.
- Source is persisted in browser `localStorage` between reloads.

### HTTP endpoints

| Method | Path | Description |
| --- | --- | --- |
| `GET` | `/` | Playground HTML page |
| `GET` | `/app.js`, `/style.css` | Embedded static assets |
| `GET` | `/api/samples` | Built-in samples plus the initial source |
| `POST` | `/api/analyze` | Body `{"source": "..."}` → full JSON analysis |
| `GET` | `/health` | `ok` liveness probe |

The JSON payload returned by `/api/analyze` (and built by
`Analysis::to_json`) contains:

- `stats`: counts for tokens, top-level groups, items, exprs, pats, types,
  bindings, diagnostics, and errors.
- `diagnostics`: severity, message, byte and UTF-16 spans, line/column, and the
  offending source line.
- `tokens`: kind, text, byte/UTF-16 spans, line/column.
- `highlights`: semantic highlight spans (`kind`, byte/UTF-16 offsets,
  line/column) shared with the LSP token classifier.
- `shrub` and `ast`: generic tree nodes (`kind`, `label`, optional byte/UTF-16
  spans and line/column, `children`) ready for rendering.
- `bindings`: id, name, scope IDs, span, line/column.
- `mir`: monomorphized bodies with locals, blocks, statements/terminators,
  loans, origins, and subset constraints (or `null` if earlier phases failed).
- `astDot` / `shrubDot`: Graphviz DOT strings.

UTF-16 offsets match browser textarea selection indices, which keeps
highlighting correct for non-ASCII source.

## Library

`vela-inspect` exposes the reusable pieces used by the CLI and server:

```rust
use vela_inspect::Analysis;

let analysis = Analysis::analyze("x := 1 + 2\n");
if !analysis.has_errors() {
    println!("{}", analysis.ast_text());
    let json = analysis.to_json();
    let _ = json;
}
```

It retains the lexer tokens, Shrubbery tree, `EnforestOutput` (unit, bindings,
identifier resolutions), diagnostics, and—when type checking succeeds—the
monomorphized `MirProgram` exposed through `mir_text()`, `mir_json()`, and
`mir_dot()`.

## Related tools and inspiration

The workflow borrows ideas from the wider compiler tooling ecosystem:

- **AST Explorer** (`astexplorer.net`) — side-by-side source and AST with
  two-way selection and multiple parser choices.
- **Tree-sitter playground** — live CST inspection and queries in the editor.
- **`rust-analyzer: Show Syntax Tree`** and `rustc -Zunpretty=ast-tree` —
  editor-integrated and CLI syntax-tree dumps for Rust.
- **`clang -Xclang -ast-dump` / `-ast-view`** — textual/JSON and Graphviz AST
  inspection.
- **ANTLR `grun -tree/-gui`** — parse-tree printouts and graphical trees.
- **Graphviz (`dot`)** — general-purpose graph rendering from DOT output.
- **Compiler Explorer** — fast, browser-based experimentation with compiler
  stages.

Natural follow-ups for Vela: expose the typed HIR and MIR fact tables in the
playground tree view, add a query/pattern search box, and expose the analysis
snapshot through the LSP as custom AST-view requests.


## Language Server (`vela-lsp`)

`vela-lsp` is built on the same `vela-inspect` analysis engine, so diagnostics,
semantic tokens, hover, and navigation stay consistent with the playground:

- **Diagnostics** from the full lexer → Shrubbery → macro enforestation → type
  checker → MIR pipeline.
- **Semantic tokens** for keywords, types, functions, macros, variables,
  properties, enum members, numbers, strings, operators, and comments.
- **Hover** showing binding scopes/definitions, function signatures, data
  fields, trait members, macro declarations, and builtin types, plus inferred
  types from the checked program.
- **Inlay hints** for inferred binding types on unannotated bindings.
- **Signature help** with active-parameter tracking using checked call sites.
- **Go to definition** for variables, bindings, functions, types, macros, and
  fields/members, including symbols imported from file modules in the current
  workspace directory.
- **Find references and rename** for local bindings and same-project symbols,
  including file-module declarations.
- **Document symbols** for functions, data types (with fields/variants),
  traits (with members), aliases, macros, and comptime declarations.
- **Completion** for keywords, builtin types, declarations, bindings, and
  typed field/method members after `.` (filtered by the identifier prefix).
- **Formatting** for whole documents (conservative whitespace/tab/blank-line
  normalization).
- **Code actions** for formatting and a quick fix that inserts a wildcard arm
  for non-exhaustive matches.

### Current LSP limitations

- Cross-file resolution follows `mod "file.vl"` declarations using open editor
  buffers or files relative to the open document; there is no workspace
  configuration yet.
- File-module diagnostics are kept out of the root document's diagnostics until
  that module is opened directly.
- References/rename for top-level names match by symbol name across files, which
  can over-approximate same-named declarations in unrelated modules.
- Formatting is intentionally conservative and does not yet reflow expressions
  or normalize operator spacing.

Rebuild the server for editor extensions with:

```bash
cargo build --release -p vela-lsp
```

See [editors/README.md](../editors/README.md) for Zed, VS Code, and Neovim
setup.
