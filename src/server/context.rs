use std::collections::HashMap;

use lsp_types::Uri;

use crate::server::settings::ServerSettings;

pub struct Document {
    pub uri: Uri,
    pub language_id: String,
    pub version: i32,
    pub text: String,
    pub tree: Option<tree_sitter::Tree>,
}

impl Document {
    pub fn reparse(&mut self) {
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&tree_sitter_pascal::LANGUAGE.into())
            .expect("pascal grammar must load");
        self.tree = parser.parse(&self.text, self.tree.as_ref());
    }
}

#[derive(Default)]
pub struct ServerContext {
    pub documents: HashMap<Uri, Document>,
    pub settings: ServerSettings,
    pub config: crate::config::ResolvedConfig,
    pub root_uri: Option<Uri>,
    pub workspace_folders: Vec<Uri>,
    pub client_name: String,
    pub hierarchical_symbols: bool,
    pub initialized: bool,
    pub shutdown_requested: bool,
    pub should_exit: bool,
}

impl ServerContext {
    /// Workspace folders minus `excludeWorkspaceFolders` entries
    /// (substring match on the path, PLAN.md §3).
    pub fn effective_workspace_folders(&self) -> Vec<Uri> {
        crate::config::paths::effective_folders(&self.settings, &self.workspace_folders)
    }
}
