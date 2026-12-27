//! Bounded, source-preserving M1 frontend. Parsing never implies binding or execution.
#![forbid(unsafe_code)]
mod ast;
mod attributes;
pub use attributes::attribute_integer;
mod lexer;
mod parser;

pub use ast::*;
pub use lexer::{Lexed, Token, TokenKind, lex};
pub use parser::{ParseResult, parse};

/// Token ceiling including EOF. Matches the 1 MiB per-module source cap: the
/// largest corpus module (~338 KB) lexes to roughly 88k tokens, and a dense
/// 1 MiB source stays inside four times that.
pub const MAX_TOKENS: usize = 262_144;
pub const MAX_NESTING: usize = 64;
pub const MAX_RECORD_FIELDS: usize = 64;
pub const MAX_DIAGNOSTICS: usize = 32;
