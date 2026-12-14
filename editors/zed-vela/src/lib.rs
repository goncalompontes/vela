use zed_extension_api::{self as zed, Result};

struct VelaExtension;

impl zed::Extension for VelaExtension {
    fn new() -> Self {
        Self
    }

    fn language_server_command(
        &mut self,
        _language_server_id: &zed::LanguageServerId,
        worktree: &zed::Worktree,
    ) -> Result<zed::Command> {
        let command = worktree
            .which("vela-lsp")
            .unwrap_or_else(|| "/home/pontes/projects/vela/target/release/vela-lsp".to_string());

        Ok(zed::Command {
            command,
            args: vec![],
            env: Default::default(),
        })
    }
}

zed::register_extension!(VelaExtension);
