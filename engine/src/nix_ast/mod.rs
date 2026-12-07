// Praxis Execution Engine
// Nix AST Module: Lexer, Abstract Syntax Tree, and Recursive Descent Parser

pub mod ast;
pub mod lexer;
pub mod parser;

pub use ast::*;
pub use lexer::{Lexer, StrPart, Token};
pub use parser::Parser;

pub fn parse_nix(source: &str) -> Result<Expr, String> {
    let mut lexer = Lexer::new(source);
    let tokens = lexer.tokenize()?;
    let mut parser = Parser::new(tokens);
    parser.parse_expression()
}

/// Parses the contents of a Nix file, resolving relative path literals
/// against the file's directory.
pub fn parse_nix_in_dir(source: &str, dir: &std::path::Path) -> Result<Expr, String> {
    let mut lexer = Lexer::with_base_dir(source, dir);
    let tokens = lexer.tokenize()?;
    let mut parser = Parser::new(tokens);
    parser.parse_expression()
}
