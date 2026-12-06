use std::io::Write;

use lsp_types::Uri;
use serde_json::Value;

use crate::lsp::transport::Transport;
use crate::pascal::directives;
use crate::server::context::ServerContext;

pub fn publish_inactive_regions<R: std::io::Read, W: Write>(
    ctx: &ServerContext,
    transport: &mut Transport<R, W>,
    uri: &Uri,
) {
    if !ctx.settings.check_inactive_regions {
        return;
    }
    let Some(doc) = ctx.documents.get(uri) else {
        return;
    };
    let regions: Vec<Value> = directives::compute_inactive_regions(&doc.text, &ctx.config.defines)
        .iter()
        .map(|r| {
            serde_json::json!({
                "startLine": r.start_line,
                "startCol": r.start_col,
                "endLine": r.end_line,
                "endCol": r.end_col,
            })
        })
        .collect();
    let params = serde_json::json!({
        "uri": uri.as_str(),
        "fileVersion": doc.version,
        "regions": regions,
    });
    let _ = transport.notify("pasls.inactiveRegions", params);
}
