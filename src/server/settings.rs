use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ServerSettings {
    pub program: String,
    pub symbol_database: String,
    pub fpc_options: Vec<String>,
    pub code_tools_config: String,
    pub config: String,
    pub maximum_completions: i64,
    pub overload_policy: String,
    pub insert_completions_as_snippets: bool,
    pub insert_completion_procedure_brackets: bool,
    pub include_workspace_folders_as_unit_paths: bool,
    pub include_workspace_folders_as_include_paths: bool,
    pub exclude_workspace_folders: Vec<String>,
    pub check_syntax: bool,
    pub publish_diagnostics: bool,
    pub show_syntax_errors: bool,
    pub workspace_symbols: bool,
    pub document_symbols: bool,
    pub minimalistic_completions: bool,
    pub ignore_text_completions: bool,
    pub scan_file_patterns: Vec<String>,
    pub check_inactive_regions: bool,
    pub flat_symbol_mode: bool,
    pub exclude_symbols: Vec<String>,
}

impl Default for ServerSettings {
    fn default() -> Self {
        Self {
            program: String::new(),
            symbol_database: String::new(),
            fpc_options: Vec::new(),
            code_tools_config: String::new(),
            config: String::new(),
            maximum_completions: 200,
            overload_policy: "Suffix".to_string(),
            insert_completions_as_snippets: true,
            insert_completion_procedure_brackets: false,
            include_workspace_folders_as_unit_paths: true,
            include_workspace_folders_as_include_paths: true,
            exclude_workspace_folders: Vec::new(),
            check_syntax: true,
            publish_diagnostics: true,
            show_syntax_errors: false,
            workspace_symbols: true,
            document_symbols: true,
            minimalistic_completions: false,
            ignore_text_completions: true,
            scan_file_patterns: vec![
                "*.pas".to_string(),
                "*.pp".to_string(),
                "*.p".to_string(),
                "*.inc".to_string(),
                "*.lpr".to_string(),
                "*.dpr".to_string(),
            ],
            check_inactive_regions: true,
            flat_symbol_mode: false,
            exclude_symbols: Vec::new(),
        }
    }
}

pub fn expand_macros(text: &str, tmpdir: &str, root: &str) -> String {
    let macros = [("tmpdir", tmpdir), ("root", root)];
    let mut out = text.to_string();
    for (name, value) in macros {
        let upper = name.to_uppercase();
        for form in [
            format!("${name}"),
            format!("${upper}"),
            format!("$({name})"),
            format!("$({upper})"),
        ] {
            out = out.replace(&form, value);
        }
    }
    out
}

impl ServerSettings {
    pub fn from_initialization_options(options: Option<serde_json::Value>) -> Self {
        match options {
            Some(value) => serde_json::from_value(value).unwrap_or_else(|_| Self::default()),
            None => Self::default(),
        }
    }

    pub fn expand(&mut self, tmpdir: &str, root: &str) {
        self.program = expand_macros(&self.program, tmpdir, root);
        for opt in &mut self.fpc_options {
            *opt = expand_macros(opt, tmpdir, root);
        }
    }
}
