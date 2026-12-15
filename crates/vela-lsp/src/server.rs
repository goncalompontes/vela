//! LSP server implementation.

use std::collections::HashMap;
use std::sync::Arc;

use tokio::sync::RwLock;
use tower_lsp::jsonrpc::Result;
use tower_lsp::lsp_types::{
    CodeActionKind, CodeActionOptions, CodeActionParams, CodeActionProviderCapability,
    CodeActionResponse, CompletionOptions, CompletionParams, CompletionResponse,
    DidChangeTextDocumentParams, DidCloseTextDocumentParams, DidOpenTextDocumentParams,
    DocumentFormattingParams, DocumentSymbolParams, DocumentSymbolResponse, GotoDefinitionParams,
    GotoDefinitionResponse, Hover, HoverParams, HoverProviderCapability, InitializeParams,
    InitializeResult, InitializedParams, InlayHint, InlayHintKind, InlayHintLabel,
    InlayHintOptions, InlayHintParams, InlayHintServerCapabilities, Location, MessageType, OneOf,
    PrepareRenameResponse, ReferenceParams, RenameOptions, RenameParams, SemanticTokens,
    SemanticTokensFullOptions, SemanticTokensLegend, SemanticTokensOptions, SemanticTokensParams,
    SemanticTokensResult, SemanticTokensServerCapabilities, ServerCapabilities, ServerInfo,
    SignatureHelp, SignatureHelpOptions, SignatureHelpParams, TextDocumentPositionParams,
    TextDocumentSyncCapability, TextDocumentSyncKind, TextEdit, Url, WorkspaceEdit,
};
use tower_lsp::{Client, LanguageServer, LspService, Server};
use vela_inspect::Analysis;

use crate::analysis::{
    LEGEND_TYPES, completion_items, definition, diagnostics, document_symbols, hover,
    semantic_tokens,
};
use crate::features;
use crate::workspace;

struct Backend {
    client: Client,
    docs: Arc<RwLock<HashMap<Url, String>>>,
    revisions: Arc<RwLock<HashMap<Url, u64>>>,
}

impl Backend {
    async fn analyze(&self, uri: &Url) -> Option<Analysis> {
        workspace::analyze_document(uri, &self.docs).await
    }

    async fn publish(&self, uri: Url, text: String) {
        let revision = {
            let mut revisions = self.revisions.write().await;
            let entry = revisions.entry(uri.clone()).or_insert(0);
            *entry += 1;
            *entry
        };
        self.docs.write().await.insert(uri.clone(), text.clone());
        let analysis = self
            .analyze(&uri)
            .await
            .unwrap_or_else(|| Analysis::analyze(&text));
        let current = self.revisions.read().await.get(&uri).copied().unwrap_or(0);
        if current != revision {
            return;
        }
        let current_diagnostics = diagnostics(&analysis);
        self.client
            .publish_diagnostics(uri.clone(), current_diagnostics, None)
            .await;
        let others = self
            .docs
            .read()
            .await
            .keys()
            .filter(|other| **other != uri)
            .cloned()
            .collect::<Vec<_>>();
        for other in others {
            if let Some(analysis) = self.analyze(&other).await {
                let diagnostics = diagnostics(&analysis);
                self.client
                    .publish_diagnostics(other, diagnostics, None)
                    .await;
            }
        }
    }
}

#[tower_lsp::async_trait]
impl LanguageServer for Backend {
    async fn initialize(&self, _: InitializeParams) -> Result<InitializeResult> {
        Ok(InitializeResult {
            capabilities: server_capabilities(),
            server_info: Some(ServerInfo {
                name: "vela-lsp".into(),
                version: Some("0.1.0".into()),
            }),
        })
    }

    async fn initialized(&self, _: InitializedParams) {
        self.client
            .log_message(MessageType::INFO, "vela-lsp initialized")
            .await;
    }

    async fn shutdown(&self) -> Result<()> {
        Ok(())
    }

    async fn did_open(&self, params: DidOpenTextDocumentParams) {
        self.publish(params.text_document.uri, params.text_document.text)
            .await;
    }

    async fn did_change(&self, params: DidChangeTextDocumentParams) {
        if let Some(change) = params.content_changes.into_iter().last() {
            self.publish(params.text_document.uri, change.text).await;
        }
    }

    async fn did_close(&self, params: DidCloseTextDocumentParams) {
        let uri = params.text_document.uri;
        self.docs.write().await.remove(&uri);
        self.revisions.write().await.remove(&uri);
        self.client.publish_diagnostics(uri, Vec::new(), None).await;
    }

    async fn semantic_tokens_full(
        &self,
        params: SemanticTokensParams,
    ) -> Result<Option<SemanticTokensResult>> {
        let Some(analysis) = self.analyze(&params.text_document.uri).await else {
            return Ok(None);
        };
        Ok(Some(SemanticTokensResult::Tokens(SemanticTokens {
            result_id: None,
            data: semantic_tokens(&analysis),
        })))
    }

    async fn hover(&self, params: HoverParams) -> Result<Option<Hover>> {
        let position = params.text_document_position_params;
        let Some(analysis) = self.analyze(&position.text_document.uri).await else {
            return Ok(None);
        };
        Ok(hover(&analysis, position.position))
    }

    async fn goto_definition(
        &self,
        params: GotoDefinitionParams,
    ) -> Result<Option<GotoDefinitionResponse>> {
        let uri = params
            .text_document_position_params
            .text_document
            .uri
            .clone();
        let Some(analysis) = self.analyze(&uri).await else {
            return Ok(None);
        };
        if let Some(location) = features::definition_location(&analysis, &params, &uri) {
            return Ok(Some(GotoDefinitionResponse::Scalar(location)));
        }
        let position = params.text_document_position_params;
        Ok(definition(&analysis, position.position, &uri).map(GotoDefinitionResponse::Scalar))
    }

    async fn document_symbol(
        &self,
        params: DocumentSymbolParams,
    ) -> Result<Option<DocumentSymbolResponse>> {
        let Some(analysis) = self.analyze(&params.text_document.uri).await else {
            return Ok(None);
        };
        Ok(Some(DocumentSymbolResponse::Nested(document_symbols(
            &analysis,
        ))))
    }

    async fn completion(&self, params: CompletionParams) -> Result<Option<CompletionResponse>> {
        let position = params.text_document_position;
        let Some(analysis) = self.analyze(&position.text_document.uri).await else {
            return Ok(None);
        };
        let items = completion_items(&analysis, position.position);
        if items.is_empty() {
            Ok(None)
        } else {
            Ok(Some(CompletionResponse::Array(items)))
        }
    }

    async fn signature_help(&self, params: SignatureHelpParams) -> Result<Option<SignatureHelp>> {
        let uri = params
            .text_document_position_params
            .text_document
            .uri
            .clone();
        let Some(analysis) = self.analyze(&uri).await else {
            return Ok(None);
        };
        Ok(features::signature_help(&analysis, &params))
    }

    async fn references(&self, params: ReferenceParams) -> Result<Option<Vec<Location>>> {
        let uri = params.text_document_position.text_document.uri.clone();
        let Some(analysis) = self.analyze(&uri).await else {
            return Ok(None);
        };
        Ok(features::references(&analysis, &params, &uri))
    }

    async fn prepare_rename(
        &self,
        params: TextDocumentPositionParams,
    ) -> Result<Option<PrepareRenameResponse>> {
        let Some(analysis) = self.analyze(&params.text_document.uri).await else {
            return Ok(None);
        };
        Ok(features::prepare_rename(&analysis, params.position))
    }

    async fn rename(&self, params: RenameParams) -> Result<Option<WorkspaceEdit>> {
        let uri = params.text_document_position.text_document.uri.clone();
        let Some(analysis) = self.analyze(&uri).await else {
            return Ok(None);
        };
        Ok(features::rename(&analysis, &params, &uri))
    }

    async fn formatting(&self, params: DocumentFormattingParams) -> Result<Option<Vec<TextEdit>>> {
        let Some(analysis) = self.analyze(&params.text_document.uri).await else {
            return Ok(None);
        };
        Ok(features::formatting(&analysis, &params))
    }

    async fn code_action(&self, params: CodeActionParams) -> Result<Option<CodeActionResponse>> {
        let uri = params.text_document.uri.clone();
        let Some(analysis) = self.analyze(&uri).await else {
            return Ok(None);
        };
        let actions = features::code_actions(&analysis, &uri, &params);
        if actions.is_empty() {
            Ok(None)
        } else {
            Ok(Some(actions))
        }
    }

    async fn inlay_hint(&self, params: InlayHintParams) -> Result<Option<Vec<InlayHint>>> {
        let Some(analysis) = self.analyze(&params.text_document.uri).await else {
            return Ok(None);
        };
        let layout = vela_inspect::SourceLayout::new(&analysis.source);
        let start = layout.offset_utf16(params.range.start.line, params.range.start.character);
        let end = layout.offset_utf16(params.range.end.line, params.range.end.character);
        let hints = vela_inspect::semantic::inlay_hints(&analysis)
            .into_iter()
            .filter(|hint| hint.span.start >= start && hint.span.start <= end)
            .map(|hint| {
                let (line, character) = layout.line_utf16(hint.span.end);
                InlayHint {
                    position: tower_lsp::lsp_types::Position { line, character },
                    label: InlayHintLabel::String(hint.label),
                    kind: Some(InlayHintKind::TYPE),
                    text_edits: None,
                    tooltip: None,
                    padding_left: Some(true),
                    padding_right: None,
                    data: None,
                }
            })
            .collect::<Vec<_>>();
        if hints.is_empty() {
            Ok(None)
        } else {
            Ok(Some(hints))
        }
    }
}

pub(crate) fn server_capabilities() -> ServerCapabilities {
    ServerCapabilities {
        text_document_sync: Some(TextDocumentSyncCapability::Kind(TextDocumentSyncKind::FULL)),
        semantic_tokens_provider: Some(SemanticTokensServerCapabilities::SemanticTokensOptions(
            SemanticTokensOptions {
                legend: SemanticTokensLegend {
                    token_types: LEGEND_TYPES.to_vec(),
                    token_modifiers: vec![],
                },
                full: Some(SemanticTokensFullOptions::Bool(true)),
                ..SemanticTokensOptions::default()
            },
        )),
        hover_provider: Some(HoverProviderCapability::Simple(true)),
        definition_provider: Some(OneOf::Left(true)),
        document_symbol_provider: Some(OneOf::Left(true)),
        completion_provider: Some(CompletionOptions {
            trigger_characters: Some(vec![".".to_owned(), ":".to_owned()]),
            ..CompletionOptions::default()
        }),
        signature_help_provider: Some(SignatureHelpOptions {
            trigger_characters: Some(vec!["(".to_owned(), ",".to_owned()]),
            retrigger_characters: Some(vec![",".to_owned()]),
            work_done_progress_options: Default::default(),
        }),
        references_provider: Some(OneOf::Left(true)),
        rename_provider: Some(OneOf::Right(RenameOptions {
            prepare_provider: Some(true),
            work_done_progress_options: Default::default(),
        })),
        document_formatting_provider: Some(OneOf::Left(true)),
        code_action_provider: Some(CodeActionProviderCapability::Options(CodeActionOptions {
            code_action_kinds: Some(vec![CodeActionKind::QUICKFIX, CodeActionKind::SOURCE]),
            work_done_progress_options: Default::default(),
            resolve_provider: None,
        })),
        inlay_hint_provider: Some(OneOf::Right(InlayHintServerCapabilities::Options(
            InlayHintOptions::default(),
        ))),
        ..ServerCapabilities::default()
    }
}

pub async fn run() {
    let stdin = tokio::io::stdin();
    let stdout = tokio::io::stdout();
    let (service, socket) = LspService::new(|client| Backend {
        client,
        docs: Arc::new(RwLock::new(HashMap::new())),
        revisions: Arc::new(RwLock::new(HashMap::new())),
    });
    Server::new(stdin, stdout, socket).serve(service).await;
}
