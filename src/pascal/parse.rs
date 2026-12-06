use tree_sitter::{Node, Parser, Tree};

pub const MAX_ERROR_COUNT: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub col: usize,
    pub message: String,
}

pub fn language() -> tree_sitter::Language {
    tree_sitter_pascal::LANGUAGE.into()
}

pub fn parse(text: &str) -> (Tree, Vec<ParseError>) {
    let mut parser = Parser::new();
    parser
        .set_language(&language())
        .expect("pascal grammar must load");
    let tree = parser.parse(text, None).expect("parsing is infallible");
    let mut errors = Vec::new();
    collect_errors(tree.root_node(), &mut errors);
    errors.truncate(MAX_ERROR_COUNT);
    (tree, errors)
}

fn collect_errors(node: Node, errors: &mut Vec<ParseError>) {
    if node.is_missing() {
        errors.push(ParseError {
            line: node.start_position().row,
            col: node.start_position().column,
            message: format!("missing {}", node.kind()),
        });
    } else if node.is_error() {
        errors.push(ParseError {
            line: node.start_position().row,
            col: node.start_position().column,
            message: "syntax error".to_string(),
        });
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_errors(child, errors);
    }
}
