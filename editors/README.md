# Vela Editor Support

## Language Server capabilities

`vela-lsp` provides:

- Live diagnostics across the lexer, Shrubbery parser, and macro enforester.
- Semantic tokens for keywords, types, functions, macros, variables,
  properties, enum members, numbers, strings, operators, and comments.
- Hover information (bindings/scopes, signatures, fields, macro declarations).
- Go to definition for variables, functions, types, macros, and members.
- Document symbols for declarations and their members.
- Completion for keywords, builtin types, declarations, and bindings.

## Build `vela-lsp`

```bash
cargo build --release -p vela-lsp
# Binary is at /home/pontes/projects/vela/target/release/vela-lsp
```

## Zed (`editors/zed-vela`)

1. Open Zed and run **`zed: install dev extension`** from the Command Palette.
2. Select `/home/pontes/projects/vela/editors/zed-vela`.
3. **Enable semantic tokens in Zed settings** (Zed disables them by default, so the LSP's tokens are otherwise never requested). Add this to `~/.config/zed/settings.json`:
   ```json
   {
     "languages": {
       "Vela": {
         "semantic_tokens": "full"
       }
     }
   }
   ```
   Use `"full"` since Vela has no tree-sitter grammar in Zed yet; `"combined"` also works if you add one later.
4. Open any `.vl` file—Zed will launch `vela-lsp` (either from `PATH` or `/home/pontes/projects/vela/target/release/vela-lsp`) for live diagnostics and semantic token highlighting.
5. If highlighting doesn't appear after changing the setting, run **`editor: restart language server`** from the Command Palette (or reopen the file/Zed).

*(Note: Zed's dev-extension installer compiles `editors/zed-vela` to WASM, which requires `rustup target add wasm32-wasip1` / `wasm32-wasi` if not already installed.)*

## VS Code (`editors/vscode-vela`)

1. Install dependencies in `editors/vscode-vela` (`npm install`).
2. Symlink or copy `editors/vscode-vela` into `~/.vscode/extensions/vela-lang`, or open `editors/vscode-vela` in VS Code and press `F5` (Extension Development Host).
3. Point `"vela.lsp.path"` in VS Code settings to `/home/pontes/projects/vela/target/release/vela-lsp` (or add it to `PATH`).

## Neovim (`init.lua`)

```lua
vim.filetype.add({ extension = { vl = "vela" } })

vim.api.nvim_create_autocmd("FileType", {
  pattern = "vela",
  callback = function()
    vim.lsp.start({
      name = "vela-lsp",
      cmd = { "/home/pontes/projects/vela/target/release/vela-lsp" },
      root_dir = vim.fs.root(0, { "Cargo.toml", ".git" }),
    })
  end,
})
```
