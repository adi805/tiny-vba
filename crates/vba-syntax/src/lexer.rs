use crate::{MAX_DIAGNOSTICS, MAX_TOKENS};
use vba_diagnostics::{Diagnostic, SourceFile, Span};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Word,
    Number,
    String,
    /// VBA date/time literal `#m/d/yyyy#` (MS-DOC 2.4.4.3). The token text
    /// includes both surrounding `#` delimiters.
    Date,
    Symbol,
    Newline,
    Whitespace,
    Comment,
    Continuation,
    Eof,
}
#[derive(Clone, Debug)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}
impl Token {
    pub fn text<'a>(&self, source: &'a SourceFile) -> Result<&'a str, Diagnostic> {
        source.slice(self.span)
    }
    pub fn is_trivia(&self) -> bool {
        matches!(
            self.kind,
            TokenKind::Whitespace | TokenKind::Comment | TokenKind::Continuation
        )
    }
}
#[derive(Clone, Debug)]
pub struct Lexed {
    pub tokens: Vec<Token>,
    pub diagnostics: Vec<Diagnostic>,
}

pub fn lex(source: &SourceFile) -> Lexed {
    let mut scanner = Scanner {
        source,
        pos: 0,
        tokens: Vec::new(),
        diagnostics: Vec::new(),
        logical_has_code: false,
        satisfied_branches: Vec::new(),
        skipping: false,
    };
    scanner.scan();
    Lexed {
        tokens: scanner.tokens,
        diagnostics: scanner.diagnostics,
    }
}
struct Scanner<'a> {
    source: &'a SourceFile,
    pos: usize,
    tokens: Vec<Token>,
    diagnostics: Vec<Diagnostic>,
    logical_has_code: bool,
    /// Conditional compilation (MS-DOC 2.4.2): per-#If branch-satisfied stack.
    /// GridCraft targets modern Office, so `VBA7` and `WIN64` evaluate true.
    satisfied_branches: Vec<bool>,
    /// True while the scanner discards source inside an inactive branch.
    skipping: bool,
}
impl Scanner<'_> {
    fn remaining(&self) -> &str {
        self.source.text().get(self.pos..).unwrap_or_default()
    }
    fn peek(&self) -> Option<char> {
        self.remaining().chars().next()
    }
    fn bump(&mut self) {
        if let Some(c) = self.peek() {
            self.pos += c.len_utf8();
        }
    }
    fn emit(&mut self, kind: TokenKind, start: usize) {
        if let (Ok(a), Ok(b)) = (u32::try_from(start), u32::try_from(self.pos))
            && let Ok(span) = self.source.span(a, b)
        {
            self.tokens.push(Token { kind, span });
            if kind == TokenKind::Newline {
                self.logical_has_code = false;
            } else if !matches!(
                kind,
                TokenKind::Whitespace
                    | TokenKind::Comment
                    | TokenKind::Continuation
                    | TokenKind::Eof
            ) {
                self.logical_has_code = true;
            }
        }
    }
    fn error(&mut self, code: &'static str, message: &str, start: usize) {
        if self.diagnostics.len() < MAX_DIAGNOSTICS {
            let diagnostic = Diagnostic::new(code, message);
            let diagnostic = match (u32::try_from(start), u32::try_from(self.pos)) {
                (Ok(a), Ok(b)) => self
                    .source
                    .span(a, b)
                    .map_or(diagnostic.clone(), |s| diagnostic.at(s)),
                _ => diagnostic,
            };
            self.diagnostics.push(diagnostic);
        }
    }
    fn newline(&mut self) {
        if self.peek() == Some('\r') {
            self.bump();
        }
        if self.peek() == Some('\n') {
            self.bump();
        }
    }
    /// True when a `#` at the cursor opens a date literal. In VBA a `#` is a
    /// date delimiter only in an expression position; after a keyword that
    /// takes a file number (`As`, `Close`, `Print`, `Line Input`) it is the
    /// file-number marker instead.
    fn date_literal_allowed(&self) -> bool {
        let Some(token) = self.tokens.iter().rev().find(|t| !t.is_trivia()) else {
            return true;
        };
        let text = token.text(self.source).unwrap_or_default();
        match token.kind {
            TokenKind::Newline => true,
            TokenKind::Symbol => !matches!(text, ")" | "#"),
            TokenKind::Word => matches!(
                text.to_ascii_lowercase().as_str(),
                "then"
                    | "else"
                    | "elseif"
                    | "and"
                    | "or"
                    | "not"
                    | "xor"
                    | "eqv"
                    | "imp"
                    | "mod"
                    | "is"
                    | "like"
                    | "to"
                    | "step"
                    | "case"
                    | "while"
                    | "until"
                    | "return"
            ),
            _ => false,
        }
    }
    /// True when no significant token precedes the cursor on the current line,
    /// so a `#` here can only start a conditional-compilation directive.
    fn at_line_start(&self) -> bool {
        self.tokens
            .iter()
            .rev()
            .find(|t| !t.is_trivia())
            .is_none_or(|t| t.kind == TokenKind::Newline)
    }
    /// Consume one conditional-compilation directive line and update the
    /// branch stack. Only `#If`, `#ElseIf`, `#Else` and `#End If` are known;
    /// anything else fails closed with VBA0001.
    fn conditional_directive(&mut self) {
        let line: String = self
            .remaining()
            .chars()
            .take_while(|c| *c != '\n')
            .collect();
        while let Some(ch) = self.peek() {
            self.bump();
            if ch == '\n' {
                break;
            }
        }
        let mut words = line.split_whitespace();
        let first = words.next().unwrap_or_default().to_ascii_lowercase();
        if first == "end" {
            // `#End If` pops the innermost #If.
            let _ = self.satisfied_branches.pop();
            self.skipping = !self.satisfied_branches.last().copied().unwrap_or(true);
            return;
        }
        let condition = |directive: &str, rest: &str| -> (bool, bool) {
            // Bounded M1 grammar: `[Not] name` joined by `And`/`Or`; `Then` is
            // optional tail. VBA7/WIN64/WIN32 are true on the modern-Office
            // target; VBA6/Win16/Mac are false. Unknown names fail closed.
            // VBA directives are case-insensitive (`#If VBA7 Then` is the
            // canonical corpus spelling), so evaluate the lowercased line.
            let lowered = rest.trim().to_ascii_lowercase();
            let head = lowered.strip_suffix("then").unwrap_or(&lowered).trim();
            let head = head.strip_prefix(directive).unwrap_or("").trim();
            let mut any_term_true = false;
            let mut known = !head.is_empty();
            for term in head.split(" or ") {
                let mut term_true = true;
                for factor in term.split(" and ") {
                    let factor = factor.trim();
                    let (negated, name) = match factor.split_once(' ') {
                        Some((op, rest)) if op.eq_ignore_ascii_case("not") => (true, rest.trim()),
                        _ => (false, factor),
                    };
                    let name = name.to_ascii_lowercase();
                    let value = match name.as_str() {
                        "vba7" | "win64" | "win32" => true,
                        "vba6" | "win16" | "mac" => false,
                        _ => {
                            known = false;
                            false
                        }
                    };
                    term_true &= if negated { !value } else { value };
                }
                any_term_true |= term_true;
            }
            (any_term_true && known, known)
        };
        match first.as_str() {
            "if" => {
                let (active, known) = condition("if", &line);
                if !known {
                    self.error(
                        "VBA0001",
                        "UNSUPPORTED: conditional compilation expression",
                        self.pos,
                    );
                }
                self.satisfied_branches.push(active);
                self.skipping = !active;
            }
            "elseif" => {
                let done = self.satisfied_branches.last().copied();
                match done {
                    Some(true) => self.skipping = true,
                    Some(false) => {
                        let (active, known) = condition("elseif", &line);
                        if !known {
                            self.error(
                                "VBA0001",
                                "UNSUPPORTED: conditional compilation expression",
                                self.pos,
                            );
                        }
                        if let Some(slot) = self.satisfied_branches.last_mut() {
                            *slot = active;
                        }
                        self.skipping = !active;
                    }
                    None => self.error("VBA0001", "UNSUPPORTED: #ElseIf outside #If", self.pos),
                }
            }
            "else" => match self.satisfied_branches.last_mut() {
                Some(done) if *done => self.skipping = true,
                Some(done) => {
                    *done = true;
                    self.skipping = false;
                }
                None => self.error("VBA0001", "UNSUPPORTED: #Else outside #If", self.pos),
            },
            _ => self.error(
                "VBA0001",
                "UNSUPPORTED: conditional compilation directive",
                self.pos,
            ),
        }
    }
    fn scan(&mut self) {
        while let Some(c) = self.peek() {
            if self.tokens.len() >= MAX_TOKENS - 1 {
                self.error("VBA0102", "frontend token budget exceeded", self.pos);
                break;
            }
            let start = self.pos;
            if self.skipping {
                if c == '#' && self.at_line_start() {
                    self.bump();
                    self.conditional_directive();
                } else {
                    // Discard the whole inactive-branch line without emitting tokens.
                    while let Some(ch) = self.peek() {
                        self.bump();
                        if ch == '\n' {
                            break;
                        }
                    }
                }
                continue;
            }
            match c {
                '#' if self.at_line_start() => {
                    self.bump();
                    self.conditional_directive();
                }
                '#' => {
                    if !self.date_literal_allowed() {
                        // `As #1`, `Close #1`, `Print #1`, `Line Input #1`: the
                        // `#` marks a file number, not a date literal.
                        self.bump();
                        self.emit(TokenKind::Symbol, start);
                        continue;
                    }
                    self.bump();
                    let mut closed = false;
                    while let Some(ch) = self.peek() {
                        self.bump();
                        if ch == '#' {
                            closed = true;
                            break;
                        }
                        if ch == '\n' {
                            break;
                        }
                    }
                    if !closed {
                        self.error("VBA0001", "UNSUPPORTED: unterminated date literal", start);
                    }
                    self.emit(TokenKind::Date, start);
                }
                ' ' | '\t' => {
                    while matches!(self.peek(), Some(' ' | '\t')) {
                        self.bump();
                    }
                    self.emit(TokenKind::Whitespace, start);
                }
                '\r' | '\n' => {
                    self.newline();
                    self.emit(TokenKind::Newline, start);
                }
                '\'' => {
                    while self.peek().is_some_and(|c| c != '\r' && c != '\n') {
                        self.bump();
                    }
                    self.emit(TokenKind::Comment, start);
                }
                '_' => {
                    let previous_space = self
                        .source
                        .text()
                        .get(..start)
                        .and_then(|s| s.chars().next_back())
                        .is_some_and(|c| c == ' ' || c == '\t');
                    self.bump();
                    while matches!(self.peek(), Some(' ' | '\t')) {
                        self.bump();
                    }
                    let has_code = self.logical_has_code;
                    if previous_space && has_code && matches!(self.peek(), Some('\r' | '\n')) {
                        self.newline();
                        self.emit(TokenKind::Continuation, start);
                    } else {
                        self.error("VBA0100", "invalid explicit line continuation", start);
                        self.emit(TokenKind::Symbol, start);
                    }
                }
                '"' => {
                    self.bump();
                    let mut closed = false;
                    while let Some(c) = self.peek() {
                        if c == '\r' || c == '\n' {
                            break;
                        }
                        self.bump();
                        if c == '"' {
                            if self.peek() == Some('"') {
                                self.bump();
                            } else {
                                closed = true;
                                break;
                            }
                        }
                    }
                    if !closed {
                        self.error("VBA0100", "unterminated string literal", start);
                    }
                    self.emit(TokenKind::String, start);
                }
                c if c.is_ascii_alphabetic() => {
                    self.bump();
                    while self
                        .peek()
                        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
                    {
                        self.bump();
                    }
                    let word = self.source.text().get(start..self.pos).unwrap_or_default();
                    if word.eq_ignore_ascii_case("Rem")
                        && self.peek().is_none_or(|c| c.is_whitespace())
                    {
                        while self.peek().is_some_and(|c| c != '\r' && c != '\n') {
                            self.bump();
                        }
                        self.emit(TokenKind::Comment, start);
                    } else {
                        if self.type_suffix(true) {
                            self.bump();
                        }
                        self.emit(TokenKind::Word, start);
                    }
                }
                c if c.is_ascii_digit()
                    || (c == '.'
                        && self
                            .remaining()
                            .chars()
                            .nth(1)
                            .is_some_and(|c| c.is_ascii_digit())) =>
                {
                    self.decimal(start);
                    self.emit(TokenKind::Number, start);
                }
                '&' if self
                    .remaining()
                    .chars()
                    .nth(1)
                    .is_some_and(|c| matches!(c, 'h' | 'H' | 'o' | 'O')) =>
                {
                    self.bump();
                    let hex = matches!(self.peek(), Some('h' | 'H'));
                    self.bump();
                    let digits = self.pos;
                    while self.peek().is_some_and(|c| {
                        if hex {
                            c.is_ascii_hexdigit()
                        } else {
                            matches!(c, '0'..='7')
                        }
                    }) {
                        self.bump();
                    }
                    if digits == self.pos {
                        self.error("VBA0100", "expected radix digits", start);
                    }
                    if self.type_suffix(false) {
                        self.bump();
                    }
                    self.emit(TokenKind::Number, start);
                }
                '(' | ')' | ',' | '.' | ':' | '+' | '-' | '*' | '/' | '\\' | '^' | '&' | '='
                | '<' | '>' => {
                    self.bump();
                    if matches!(
                        (c, self.peek()),
                        (':', Some('=')) | ('<', Some('=' | '>')) | ('>', Some('='))
                    ) {
                        self.bump();
                    }
                    self.emit(TokenKind::Symbol, start);
                }
                _ => {
                    self.bump();
                    self.error(
                        "VBA0001",
                        "UNSUPPORTED: character or literal form in M1",
                        start,
                    );
                    self.emit(TokenKind::Symbol, start);
                }
            }
        }
        self.emit(TokenKind::Eof, self.pos);
    }
    fn type_suffix(&self, identifier: bool) -> bool {
        match self.peek() {
            Some('%' | '!' | '#' | '@') => true,
            Some('$') => identifier,
            // Ambiguous adjacent &, ^ are operators; separated suffix forms are preserved.
            Some('&' | '^') => self
                .remaining()
                .chars()
                .nth(1)
                .is_none_or(|c| c.is_whitespace() || matches!(c, ',' | ')' | ':' | '=')),
            _ => false,
        }
    }
    fn decimal(&mut self, start: usize) {
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.bump();
        }
        if self.peek() == Some('.') {
            self.bump();
            while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                self.bump();
            }
        }
        if matches!(self.peek(), Some('e' | 'E' | 'd' | 'D')) {
            self.bump();
            if matches!(self.peek(), Some('+' | '-')) {
                self.bump();
            }
            let exponent = self.pos;
            while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                self.bump();
            }
            if self.pos == exponent {
                self.error("VBA0100", "expected exponent digits", start);
            }
        }
        if self.type_suffix(false) {
            self.bump();
        }
    }
}
