use lsp_types::{
    CompletionOptions, DeclarationCapability, ExecuteCommandOptions, HoverProviderCapability,
    ImplementationProviderCapability, InitializeParams, InitializeResult, OneOf, RenameOptions,
    ServerCapabilities, ServerInfo, SignatureHelpOptions, TextDocumentSyncCapability,
    TextDocumentSyncKind, TextDocumentSyncOptions, TextDocumentSyncSaveOptions,
    WorkspaceFoldersServerCapabilities, WorkspaceServerCapabilities,
};
use serde_json::Value;

use crate::lsp::jsonrpc::ResponseError;
use crate::server::context::ServerContext;

pub const COMMANDS: [&str; 10] = [
    "pasls.completeCode",
    "pascaloxide.completeCode",
    "pasls.formatCode",
    "pascaloxide.formatCode",
    "pasls.invertAssignment",
    "pascaloxide.invertAssignment",
    "pasls.removeEmptyMethods",
    "pascaloxide.removeEmptyMethods",
    "pasls.removeUnusedUnits",
    "pascaloxide.removeUnusedUnits",
];

pub fn capabilities() -> ServerCapabilities {
    ServerCapabilities {
        // Phase B: open/close + save notifications are honored; change stays
        // Full (locked).
        text_document_sync: Some(TextDocumentSyncCapability::Options(
            TextDocumentSyncOptions {
                open_close: Some(true),
                change: Some(TextDocumentSyncKind::FULL),
                save: Some(TextDocumentSyncSaveOptions::Supported(true)),
                ..Default::default()
            },
        )),
        completion_provider: Some(CompletionOptions {
            trigger_characters: Some(vec![".".to_string(), "^".to_string()]),
            ..Default::default()
        }),
        hover_provider: Some(HoverProviderCapability::Simple(true)),
        definition_provider: Some(OneOf::Left(true)),
        declaration_provider: Some(DeclarationCapability::Simple(true)),
        implementation_provider: Some(ImplementationProviderCapability::Simple(true)),
        references_provider: Some(OneOf::Left(true)),
        document_highlight_provider: Some(OneOf::Left(true)),
        document_symbol_provider: Some(OneOf::Left(true)),
        workspace_symbol_provider: Some(OneOf::Left(true)),
        signature_help_provider: Some(SignatureHelpOptions {
            trigger_characters: Some(vec!["(".to_string(), ")".to_string(), ",".to_string()]),
            ..Default::default()
        }),
        rename_provider: Some(OneOf::Right(RenameOptions {
            prepare_provider: Some(true),
            work_done_progress_options: Default::default(),
        })),
        execute_command_provider: Some(ExecuteCommandOptions {
            commands: COMMANDS.iter().map(|c| c.to_string()).collect(),
            ..Default::default()
        }),
        workspace: Some(WorkspaceServerCapabilities {
            workspace_folders: Some(WorkspaceFoldersServerCapabilities {
                supported: Some(true),
                change_notifications: Some(OneOf::Left(false)),
            }),
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub fn initialize(
    ctx: &mut ServerContext,
    params: Option<Value>,
) -> Result<Option<Value>, ResponseError> {
    let params: InitializeParams = match params {
        Some(v) => serde_json::from_value(v)
            .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INVALID_PARAMS, e.to_string()))?,
        None => Default::default(),
    };
    #[allow(deprecated)]
    let root_uri = params.root_uri;
    ctx.root_uri = root_uri;
    ctx.workspace_folders = match params.workspace_folders {
        Some(folders) => folders.into_iter().map(|f| f.uri).collect(),
        None => ctx.root_uri.clone().into_iter().collect(),
    };
    if let Some(info) = params.client_info {
        ctx.client_name = info.name;
    }
    ctx.hierarchical_symbols = params
        .capabilities
        .text_document
        .and_then(|td| td.document_symbol)
        .and_then(|ds| ds.hierarchical_document_symbol_support)
        .unwrap_or(false);
    ctx.settings = crate::server::settings::ServerSettings::from_initialization_options(
        params.initialization_options,
    );
    let tmpdir = std::env::temp_dir().to_string_lossy().into_owned();
    let root = ctx
        .root_uri
        .as_ref()
        .map(|u| u.to_string())
        .unwrap_or_default();
    ctx.settings.expand(&tmpdir, &root);
    ctx.config =
        crate::config::discover(&ctx.settings, ctx.root_uri.as_ref(), &ctx.workspace_folders);
    // Log the resolved config to stderr for zed://logs diagnosis: makes the
    // FPCDIR/LAZARUSDIR env/XML/probe resolution visible in the editor logs.
    eprintln!(
        "pascaloxide: initialize config: defines={:?} unit_paths={:?} fpc_source_dir={:?} lazarus_dir={:?}",
        ctx.config.defines,
        ctx.config.unit_paths,
        ctx.config.fpc_source_dir,
        ctx.config.lazarus_dir,
    );
    let result = InitializeResult {
        capabilities: capabilities(),
        server_info: Some(ServerInfo {
            name: "pascaloxide".to_string(),
            version: Some(env!("CARGO_PKG_VERSION").to_string()),
        }),
    };
    serde_json::to_value(result)
        .map(Some)
        .map_err(|e| ResponseError::new(crate::lsp::jsonrpc::INTERNAL_ERROR, e.to_string()))
}

pub fn shutdown(ctx: &mut ServerContext) -> Result<Option<Value>, ResponseError> {
    ctx.shutdown_requested = true;
    Ok(None)
}
