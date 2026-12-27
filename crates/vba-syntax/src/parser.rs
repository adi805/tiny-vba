use crate::*;
use vba_diagnostics::{Diagnostic, SourceFile, Span, StatementId};

type PResult<T> = Result<T, Diagnostic>;
#[derive(Clone, Debug)]
pub struct ParseResult {
    pub module: Module,
    pub diagnostics: Vec<Diagnostic>,
}
impl ParseResult {
    pub fn syntax_valid(&self) -> bool {
        self.diagnostics.is_empty()
    }
}

/// Parse the documented M1 subset. A recovered tree with diagnostics is never valid syntax.
pub fn parse(source: &SourceFile, kind: ModuleKind) -> PResult<ParseResult> {
    let lexed = lex(source);
    let eof = Token {
        kind: TokenKind::Eof,
        span: source.span(source.text().len() as u32, source.text().len() as u32)?,
    };
    let significant: Vec<Token> = lexed
        .tokens
        .iter()
        .filter(|t| !t.is_trivia())
        .cloned()
        .collect();
    let mut parser = Parser {
        source,
        tokens: &significant,
        eof,
        pos: 0,
        depth: 0,
        ordinal: 0,
        diagnostics: lexed.diagnostics,
        member_attributes: Vec::new(),
        property_result: None,
    };
    let mut module = Module {
        source: source.clone(),
        tokens: lexed.tokens,
        kind,
        attributes: Vec::new(),
        export_header: None,
        options: Vec::new(),
        declarations: Vec::new(),
        types: Vec::new(),
        procedures: Vec::new(),
    };
    // Lexical failures retain the lossless token stream, without claiming a valid recovered AST.
    parser.module(&mut module);
    module.attributes.append(&mut parser.member_attributes);
    for attribute in &module.attributes {
        if let AttributeOwner::Member(name) = &attribute.owner
            && !module
                .procedures
                .iter()
                .any(|p| p.name.spelling.eq_ignore_ascii_case(name))
            && !module
                .declarations
                .iter()
                .any(|d| d.name.spelling.eq_ignore_ascii_case(name))
        {
            parser.record(
                Diagnostic::new(
                    "VBA0101",
                    "attribute target is not a declared module member",
                )
                .at(attribute.span),
            );
        }
    }
    module
        .attributes
        .sort_by_key(|attribute| attribute.span.start());
    for diagnostic in crate::attributes::validate(&module) {
        parser.record(diagnostic);
    }
    Ok(ParseResult {
        module,
        diagnostics: parser.diagnostics,
    })
}
struct Parser<'a> {
    source: &'a SourceFile,
    tokens: &'a [Token],
    eof: Token,
    pos: usize,
    depth: usize,
    ordinal: u32,
    diagnostics: Vec<Diagnostic>,
    member_attributes: Vec<Attribute>,
    property_result: Option<String>,
}
impl Parser<'_> {
    fn token(&self) -> &Token {
        self.tokens.get(self.pos).unwrap_or(&self.eof)
    }
    fn text(&self) -> &str {
        self.token().text(self.source).unwrap_or_default()
    }
    fn at(&self, text: &str) -> bool {
        self.text().eq_ignore_ascii_case(text)
    }
    fn look(&self, offset: usize, text: &str) -> bool {
        self.tokens
            .get(self.pos.saturating_add(offset))
            .and_then(|t| t.text(self.source).ok())
            .is_some_and(|s| s.eq_ignore_ascii_case(text))
    }
    fn bump(&mut self) -> Token {
        let token = self.token().clone();
        if token.kind != TokenKind::Eof {
            self.pos += 1;
        }
        token
    }
    fn eat(&mut self, text: &str) -> bool {
        if self.at(text) {
            self.bump();
            true
        } else {
            false
        }
    }
    fn error(&self, message: impl Into<String>) -> Diagnostic {
        Diagnostic::new("VBA0101", message).at(self.token().span)
    }
    fn unsupported(&self, feature: &str) -> Diagnostic {
        Diagnostic::unsupported(feature).at(self.token().span)
    }
    fn require(&mut self, text: &str) -> PResult<Token> {
        if self.at(text) {
            Ok(self.bump())
        } else {
            Err(self.error(format!("expected {text}")))
        }
    }
    fn end(&self) -> bool {
        matches!(self.token().kind, TokenKind::Eof | TokenKind::Newline) || self.at(":")
    }
    fn separators(&mut self) {
        while self.token().kind == TokenKind::Newline || self.at(":") {
            self.bump();
        }
    }
    fn boundary(&mut self) -> PResult<()> {
        if self.end() {
            self.separators();
            Ok(())
        } else {
            Err(self.error("expected end of statement"))
        }
    }
    fn span(&self, start: Span) -> PResult<Span> {
        let end = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map_or(start.end(), |t| t.span.end());
        self.source.span(start.start(), end.max(start.end()))
    }
    fn site(&mut self, span: Span) -> PResult<StatementSite> {
        let ordinal = self.ordinal;
        self.ordinal = self
            .ordinal
            .checked_add(1)
            .ok_or_else(|| self.error("statement identity overflow"))?;
        Ok(StatementSite {
            id: StatementId {
                source: self.source.id(),
                ordinal,
            },
            span,
        })
    }
    fn record(&mut self, error: Diagnostic) {
        if self.diagnostics.len() < MAX_DIAGNOSTICS {
            self.diagnostics.push(error);
        }
    }
    fn recover(&mut self, before: usize) {
        if self.pos == before && self.token().kind != TokenKind::Eof {
            self.bump();
        }
        while !self.end() {
            self.bump();
        }
        self.separators();
    }
    fn nested<T>(&mut self, work: impl FnOnce(&mut Self) -> PResult<T>) -> PResult<T> {
        if self.depth >= MAX_NESTING {
            return Err(
                Diagnostic::new("VBA0102", "frontend nesting budget exceeded")
                    .at(self.token().span),
            );
        }
        self.depth += 1;
        let result = work(self);
        self.depth -= 1;
        result
    }
    fn reserved_identifier(&self) -> bool {
        reserved(self.text())
            && !self
                .property_result
                .as_ref()
                .is_some_and(|name| name.eq_ignore_ascii_case(self.text()))
    }
    fn name(&mut self) -> PResult<Name> {
        if self.token().kind != TokenKind::Word || self.reserved_identifier() {
            return Err(self.error("expected identifier"));
        }
        let token = self.bump();
        let spelling = token.text(self.source)?.to_owned();
        if spelling.len() > 128 {
            return Err(Diagnostic::new("VBA0102", "identifier budget exceeded").at(token.span));
        }
        Ok(Name {
            spelling,
            span: token.span,
        })
    }
    fn member_name(&mut self) -> PResult<Name> {
        if self.token().kind != TokenKind::Word {
            return Err(self.error("expected member name"));
        }
        let token = self.bump();
        if token.text(self.source)?.len() > 128 {
            return Err(Diagnostic::new("VBA0102", "identifier budget exceeded").at(token.span));
        }
        Ok(Name {
            spelling: token.text(self.source)?.into(),
            span: token.span,
        })
    }
    fn expression(&self, span: Span, kind: ExprKind) -> PResult<Expr> {
        let depth = 1 + match &kind {
            ExprKind::Parenthesized(value) | ExprKind::Unary { value, .. } => value.depth,
            ExprKind::Binary { left, right, .. } => left.depth.max(right.depth),
            ExprKind::Member { target, .. } => target.depth,
            ExprKind::Apply { target, arguments } => arguments
                .iter()
                .filter_map(|a| a.value.as_ref().map(|v| v.depth))
                .max()
                .unwrap_or(0)
                .max(target.depth),
            _ => 0,
        };
        if depth > MAX_NESTING {
            return Err(Diagnostic::new("VBA0102", "syntax tree depth budget exceeded").at(span));
        }
        Ok(Expr { span, kind, depth })
    }
    fn ty(&mut self) -> PResult<Option<Name>> {
        self.type_clause(false, false).map(|clause| clause.name)
    }
    /// `As <Type>` for a function result. Unlike a variable declaration, VBA lets a
    /// function return `As Type()`, an array of the named type.
    fn result_type(&mut self) -> PResult<TypeClause> {
        self.type_clause(false, true)
    }
    fn type_clause(&mut self, allow_new: bool, allow_array: bool) -> PResult<TypeClause> {
        if !self.eat("As") {
            return Ok(TypeClause::default());
        }
        let auto_new = self.eat("New");
        if auto_new && !allow_new {
            return Err(self.unsupported("As New outside a variable declaration"));
        }
        let mut name = self.name()?;
        if self.eat(".") {
            let member = self.member_name()?;
            name.spelling.push('.');
            name.spelling.push_str(&member.spelling);
            name.span = self.source.span(name.span.start(), member.span.end())?;
        }
        if self.at(".") || self.at("*") {
            return Err(self.unsupported("deeply qualified, fixed-length or array type"));
        }
        let array = if self.at("(") {
            if !allow_array {
                return Err(self.unsupported("deeply qualified, fixed-length or array type"));
            }
            self.require("(")?;
            self.require(")")?;
            true
        } else {
            false
        };
        Ok(TypeClause {
            name: Some(name),
            auto_new,
            array,
        })
    }
    fn visibility(&mut self) -> Visibility {
        if self.eat("Public") {
            Visibility::Public
        } else if self.eat("Private") {
            Visibility::Private
        } else if self.eat("Friend") {
            Visibility::Friend
        } else {
            Visibility::Default
        }
    }
    fn module(&mut self, module: &mut Module) {
        self.separators();
        while self.token().kind != TokenKind::Eof && self.diagnostics.len() < MAX_DIAGNOSTICS {
            let before = self.pos;
            let result = self.item(module);
            if let Err(error) = result {
                self.record(error);
                self.recover(before);
            }
            self.separators();
        }
    }
    fn item(&mut self, module: &mut Module) -> PResult<()> {
        if self.at("VERSION") {
            if module.kind == ModuleKind::Standard || self.pos != 0 {
                return Err(self.error("VERSION is only supported at the start of a class export"));
            }
            let start = self.bump().span;
            self.require("1.0")?;
            self.require("CLASS")?;
            self.metadata_boundary()?;
            self.separators();
            if self.eat("BEGIN") {
                self.metadata_boundary()?;
                self.separators();
                let mut properties = 0usize;
                while !self.at("END") && self.token().kind != TokenKind::Eof {
                    if properties >= 128 {
                        return Err(self.error("class export property limit"));
                    }
                    self.name()?;
                    self.require("=")?;
                    self.attribute_literal()?;
                    self.metadata_boundary()?;
                    self.separators();
                    properties += 1;
                }
                self.require("END")?;
                self.metadata_boundary()?;
            }
            module.export_header = Some(self.span(start)?);
            return Ok(());
        }
        if self.at("Attribute") {
            let attribute = self.attribute()?;
            module.attributes.push(attribute);
            return Ok(());
        }
        if self.at("Option") {
            let start = self.bump().span;
            let option = if self.eat("Explicit") {
                ModuleOption::Explicit(self.span(start)?)
            } else if self.eat("Base") {
                let value = if self.eat("0") {
                    0
                } else if self.eat("1") {
                    1
                } else {
                    return Err(self.error("Option Base requires 0 or 1"));
                };
                ModuleOption::Base {
                    value,
                    span: self.span(start)?,
                }
            } else if self.eat("Compare") {
                let text = if self.eat("Text") {
                    true
                } else {
                    self.require("Binary")?;
                    false
                };
                ModuleOption::Compare {
                    text,
                    span: self.span(start)?,
                }
            } else if self.eat("Private") {
                self.require("Module")?;
                ModuleOption::Private(self.span(start)?)
            } else {
                return Err(self.unsupported("module option"));
            };
            self.boundary()?;
            module.options.push(option);
            return Ok(());
        }
        let declaration_start = self.token().span;
        let visibility = self.visibility();
        if self.at("Sub") || self.at("Function") || self.at("Property") || self.at("Event") {
            let procedure = self.procedure(visibility, declaration_start)?;
            module.procedures.push(procedure);
            return Ok(());
        }
        if self.at("Declare") {
            let procedure = self.external_declare(visibility, declaration_start)?;
            module.procedures.push(procedure);
            return Ok(());
        }
        if self.at("Dim") || self.at("Const") {
            let constant = self.eat("Const");
            if !constant {
                self.require("Dim")?;
            }
            let declarations = self.declarations(visibility, constant)?;
            self.boundary()?;
            module.declarations.extend(declarations);
            return Ok(());
        }
        if self.at("Type") {
            let record = self.record_type(visibility, declaration_start)?;
            module.types.push(record);
            return Ok(());
        }
        if visibility != Visibility::Default {
            if self.at("Property") || self.at("Event") || self.at("Enum") {
                return Err(self.unsupported("declaration kind"));
            }
            let declarations = self.declarations(visibility, false)?;
            self.boundary()?;
            module.declarations.extend(declarations);
            return Ok(());
        }
        Err(self.unsupported("module declaration"))
    }
    /// `[Public|Private] Type Name` … `End Type`. Fields are scalar or array
    /// declarations with an explicit type; a record with no fields is rejected
    /// because Office refuses to compile one, and an empty record would silently
    /// become a zero-sized value in the binder.
    fn record_type(
        &mut self,
        visibility: Visibility,
        declaration_start: Span,
    ) -> PResult<RecordType> {
        self.require("Type")?;
        let name = self.name()?;
        self.boundary()?;
        self.separators();
        let mut fields = Vec::new();
        while !self.end() && !self.at("End") {
            if fields.len() >= MAX_RECORD_FIELDS {
                return Err(Diagnostic::new("VBA0102", "record field budget exceeded")
                    .at(self.token().span));
            }
            let start = self.token().span;
            let field = self.name()?;
            let dimensions = if self.eat("(") {
                Some(self.dimensions()?)
            } else {
                None
            };
            let Some(ty) = self.ty()? else {
                return Err(Diagnostic::new("VBA0101", "record field requires a type").at(start));
            };
            self.boundary()?;
            self.separators();
            fields.push(RecordField {
                name: field,
                dimensions,
                ty,
                span: self.span(start)?,
            });
        }
        self.require("End")?;
        self.require("Type")?;
        if fields.is_empty() {
            return Err(Diagnostic::new("VBA0101", "empty user-defined type").at(name.span));
        }
        let span = self.span(declaration_start)?;
        self.boundary()?;
        Ok(RecordType {
            visibility,
            name,
            fields,
            span,
        })
    }
    fn metadata_boundary(&mut self) -> PResult<()> {
        if self.token().kind == TokenKind::Newline {
            self.bump();
            Ok(())
        } else if self.token().kind == TokenKind::Eof {
            Ok(())
        } else {
            Err(self.error("metadata requires a standalone physical line"))
        }
    }
    fn attribute_literal(&mut self) -> PResult<Expr> {
        let value = self.expr(0)?;
        let valid = matches!(
            value.kind,
            ExprKind::String(_) | ExprKind::Number(_) | ExprKind::Boolean(_)
        ) || matches!(&value.kind, ExprKind::Unary { op, value } if (op == "-" || op == "+") && matches!(value.kind, ExprKind::Number(_)));
        if !valid {
            return Err(
                Diagnostic::new("VBA0101", "attribute requires a literal value").at(value.span),
            );
        }
        Ok(value)
    }
    fn attribute(&mut self) -> PResult<Attribute> {
        let start = self.require("Attribute")?.span;
        let before = self
            .source
            .text()
            .get(..start.start() as usize)
            .unwrap_or_default();
        if !before
            .rsplit(['\r', '\n'])
            .next()
            .unwrap_or_default()
            .trim()
            .is_empty()
        {
            return Err(
                Diagnostic::new("VBA0101", "attribute requires its own physical line").at(start),
            );
        }
        let mut path = vec![self.member_name()?];
        while self.eat(".") {
            path.push(self.member_name()?);
        }
        self.require("=")?;
        let value = self.attribute_literal()?;
        let mut additional_values = Vec::new();
        while self.eat(",") {
            if additional_values.len() >= 15 {
                return Err(self.error("attribute value limit"));
            }
            additional_values.push(self.attribute_literal()?);
        }
        let owner = if path.len() == 1 {
            AttributeOwner::Module
        } else {
            AttributeOwner::Member(
                path.first()
                    .map(|name| name.spelling.clone())
                    .unwrap_or_default(),
            )
        };
        let span = self.span(start)?;
        self.metadata_boundary()?;
        Ok(Attribute {
            owner,
            path,
            value,
            additional_values,
            span,
        })
    }
    fn declarations(
        &mut self,
        visibility: Visibility,
        constant: bool,
    ) -> PResult<Vec<Declaration>> {
        let mut result = Vec::new();
        loop {
            let with_events = self.eat("WithEvents");
            if with_events && constant {
                return Err(self.error("WithEvents cannot declare a constant"));
            }
            let name = self.name()?;
            let start = name.span;
            let dimensions = if self.eat("(") {
                Some(self.dimensions()?)
            } else {
                None
            };
            let clause = self.type_clause(true, false)?;
            let (ty, auto_new) = (clause.name, clause.auto_new);
            if auto_new && (constant || with_events) {
                return Err(self.error("As New cannot be combined with Const or WithEvents"));
            }
            let value = if constant {
                self.require("=")?;
                Some(self.expr(0)?)
            } else {
                None
            };
            result.push(Declaration {
                auto_new,
                with_events,
                dimensions,
                persistent: false,
                name,
                ty,
                constant: value,
                visibility,
                span: self.span(start)?,
            });
            if !self.eat(",") {
                break;
            }
        }
        Ok(result)
    }
    fn dimensions(&mut self) -> PResult<Vec<(Expr, Expr)>> {
        let mut dimensions = Vec::new();
        if !self.at(")") {
            loop {
                if dimensions.len() >= 8 {
                    return Err(self.error("array rank exceeds 8"));
                }
                let first = self.expr(0)?;
                let (lower, upper) = if self.eat("To") {
                    (first, self.expr(0)?)
                } else {
                    let lower = self.expression(first.span, ExprKind::Number("0".into()))?;
                    (lower, first)
                };
                dimensions.push((lower, upper));
                if !self.eat(",") {
                    break;
                }
            }
        }
        self.require(")")?;
        Ok(dimensions)
    }
    fn procedure(&mut self, visibility: Visibility, declaration_start: Span) -> PResult<Procedure> {
        let token = self.bump();
        let event = token.text(self.source)?.eq_ignore_ascii_case("Event");
        let property = if token.text(self.source)?.eq_ignore_ascii_case("Property") {
            Some(if self.eat("Get") {
                PropertyKind::Get
            } else if self.eat("Let") {
                PropertyKind::Let
            } else if self.eat("Set") {
                PropertyKind::Set
            } else {
                return Err(self.error("expected Get, Let or Set"));
            })
        } else {
            None
        };
        let kind = if event
            || token.text(self.source)?.eq_ignore_ascii_case("Sub")
            || matches!(property, Some(PropertyKind::Let | PropertyKind::Set))
        {
            ProcedureKind::Sub
        } else {
            ProcedureKind::Function
        };
        let name = if property.is_some() {
            self.member_name()?
        } else {
            self.name()?
        };
        let parenthesized = self.eat("(");
        if !parenthesized && !event {
            return Err(self.error("expected ("));
        }
        let parameters = self.parameter_list(parenthesized)?;
        let result = if kind == ProcedureKind::Function {
            self.result_type()?
        } else {
            TypeClause::default()
        };
        let (result_type, result_array) = (result.name, result.array);
        self.boundary()?;
        if event {
            let span = self.span(declaration_start)?;
            let end = self.site(span)?;
            return Ok(Procedure {
                event,
                property,
                name,
                kind,
                visibility,
                parameters,
                result_type,
                result_array,
                body: Vec::new(),
                external: None,
                span,
                end,
            });
        }
        self.separators();
        while self.at("Attribute") {
            let attribute = self.attribute()?;
            if !matches!(&attribute.owner, AttributeOwner::Member(target) if target.eq_ignore_ascii_case(&name.spelling))
            {
                return Err(Diagnostic::new(
                    "VBA0101",
                    "procedure attribute must target its containing member",
                )
                .at(attribute.span));
            }
            self.member_attributes.push(attribute);
            self.separators();
        }
        self.property_result = property.as_ref().map(|_| name.spelling.clone());
        let body = self.block();
        self.property_result = None;
        let body = body?;
        let end_start = self.require("End")?.span;
        self.require(if property.is_some() {
            "Property"
        } else if kind == ProcedureKind::Sub {
            "Sub"
        } else {
            "Function"
        })?;
        let end = self.site(self.span(end_start)?)?;
        let span = self.span(declaration_start)?;
        self.boundary()?;
        Ok(Procedure {
            event,
            property,
            name,
            kind,
            visibility,
            parameters,
            result_type,
            result_array,
            body,
            external: None,
            span,
            end,
        })
    }
    fn block(&mut self) -> PResult<Vec<Statement>> {
        self.nested(|p| p.block_inner())
    }
    fn block_inner(&mut self) -> PResult<Vec<Statement>> {
        let mut body = Vec::new();
        self.separators();
        while self.token().kind != TokenKind::Eof
            && !["End", "Else", "ElseIf", "Next", "Case", "Loop"]
                .iter()
                .any(|s| self.at(s))
            && self.diagnostics.len() < MAX_DIAGNOSTICS
        {
            let before = self.pos;
            match self.statement() {
                Ok(statement) => {
                    let numeric_label = matches!(&statement.kind,StatementKind::Label(label) if label.parse::<u16>().is_ok());
                    body.push(statement);
                    if numeric_label && !self.end() {
                        continue;
                    }
                    if let Err(error) = self.boundary() {
                        self.record(error);
                        self.recover(before);
                    }
                }
                Err(error) => {
                    self.record(error);
                    self.recover(before);
                }
            }
        }
        Ok(body)
    }
    fn statement(&mut self) -> PResult<Statement> {
        self.nested(|p| p.statement_inner())
    }
    fn statement_inner(&mut self) -> PResult<Statement> {
        let start = self.token().span;
        let site = self.site(start)?;
        let line_start = self.pos == 0
            || self
                .pos
                .checked_sub(1)
                .and_then(|index| self.tokens.get(index))
                .is_some_and(|token| token.kind == TokenKind::Newline);
        let kind = if line_start
            && ((self.look(1, ":") && self.token().kind == TokenKind::Word)
                || (self.token().kind == TokenKind::Number && self.text().parse::<u16>().is_ok()))
        {
            let label = self.text().to_ascii_lowercase();
            self.bump();
            StatementKind::Label(label)
        } else if self.eat("RaiseEvent") {
            let name = self.name()?;
            let arguments = if self.eat("(") {
                if self.at(")") {
                    return Err(self.error("omit parentheses for an event without arguments"));
                }
                let arguments = self.arguments(true)?;
                self.require(")")?;
                arguments
            } else {
                Vec::new()
            };
            StatementKind::RaiseEvent { name, arguments }
        } else if self.eat("On") {
            self.require("Error")?;
            if self.eat("Resume") {
                self.require("Next")?;
                StatementKind::OnError {
                    target: None,
                    resume_next: true,
                }
            } else {
                self.require("GoTo")?;
                let target = self.text().to_ascii_lowercase();
                if !matches!(self.token().kind, TokenKind::Word | TokenKind::Number) {
                    return Err(self.error("expected error label or 0"));
                }
                self.bump();
                StatementKind::OnError {
                    target: if target == "0" { None } else { Some(target) },
                    resume_next: false,
                }
            }
        } else if self.eat("GoTo") {
            let target = self.text().to_ascii_lowercase();
            if !matches!(self.token().kind, TokenKind::Word | TokenKind::Number) {
                return Err(self.error("expected label"));
            }
            self.bump();
            StatementKind::GoTo(target)
        } else if self.eat("Resume") {
            let next = self.eat("Next");
            let target = if !next && !self.end() {
                let target = self.text().to_ascii_lowercase();
                self.bump();
                Some(target)
            } else {
                None
            };
            StatementKind::Resume { target, next }
        } else if self.eat("ReDim") {
            let preserve = self.eat("Preserve");
            let name = self.name()?;
            self.require("(")?;
            let dimensions = self.dimensions()?;
            let ty = self.ty()?;
            StatementKind::ReDim {
                name,
                dimensions,
                ty,
                preserve,
            }
        } else if self.eat("Erase") {
            StatementKind::Erase(self.name()?)
        } else if self.eat("Static") {
            let mut declarations = self.declarations(Visibility::Default, false)?;
            for declaration in &mut declarations {
                declaration.persistent = true;
            }
            StatementKind::Declare(declarations)
        } else if self.eat("Dim") {
            StatementKind::Declare(self.declarations(Visibility::Default, false)?)
        } else if self.eat("Const") {
            StatementKind::Declare(self.declarations(Visibility::Default, true)?)
        } else if self.eat("If") {
            return self.if_statement(start, site);
        } else if self.eat("With") {
            return self.with_statement(start, site);
        } else if self.eat("For") {
            return self.for_statement(start, site);
        } else if self.eat("Do") {
            return self.do_statement(start, site);
        } else if self.eat("Select") {
            return self.select_statement(start, site);
        } else if self.at("Load") || self.at("Unload") {
            let unload = self.eat("Unload");
            if !unload {
                self.require("Load")?;
            }
            StatementKind::FormLifecycle {
                target: self.expr(0)?,
                unload,
            }
        } else if self.eat("Stop") {
            StatementKind::Stop
        } else if self.eat("Randomize") {
            let number = if self.eat("(") {
                let value = if self.at(")") {
                    None
                } else {
                    Some(self.expr(0)?)
                };
                self.require(")")?;
                value
            } else if self.end() || self.at(":") || self.at("Else") {
                None
            } else {
                Some(self.expr(0)?)
            };
            StatementKind::Randomize(number)
        } else if self.eat("Open") {
            self.file_open()?
        } else if self.eat("Close") {
            self.file_close()?
        } else if self.eat("Print") {
            self.file_print()?
        } else if self.eat("Write") {
            self.file_write()?
        } else if self.at("Line") && self.look(1, "Input") {
            self.bump();
            self.bump();
            self.line_input()?
        } else if self.eat("MkDir") {
            StatementKind::MkDir(self.expr(0)?)
        } else if self.eat("Exit") {
            let kind = if self.eat("Sub") {
                ExitKind::Sub
            } else if self.eat("Function") {
                ExitKind::Function
            } else if self.eat("Property") {
                ExitKind::Property
            } else if self.eat("For") {
                ExitKind::For
            } else if self.eat("Do") {
                ExitKind::Do
            } else {
                return Err(self.unsupported("Exit target"));
            };
            StatementKind::Exit(kind)
        } else if self.eat("Call") {
            let target = self.target(false, false)?;
            let arguments = if self.eat("(") {
                let args = self.arguments(true)?;
                self.require(")")?;
                args
            } else {
                Vec::new()
            };
            StatementKind::Call {
                target,
                arguments,
                explicit: true,
            }
        } else {
            if self.token().kind != TokenKind::Word || self.reserved_identifier() {
                // Let/Set are handled explicitly; other statement keywords fail closed.
                if !self.at("Let") && !self.at("Set") && !self.at(".") {
                    return Err(self.unsupported("statement kind"));
                }
            }
            let object = self.eat("Set");
            let explicit_let = !object && self.eat("Let");
            // A bare statement target excludes the terminal argument parentheses. Parse a candidate
            // with postfix applications for assignment; rewind for implicit call syntax if no '='.
            let target_start = self.pos;
            let candidate = self.target(true, false);
            if let Ok(target) = candidate.as_ref()
                && self.eat("=")
            {
                if !assignable(target) {
                    return Err(self.error("invalid assignment target"));
                }
                let value = self.expr(0)?;
                let kind = StatementKind::Assign {
                    target: target.clone(),
                    value,
                    object,
                    explicit_let,
                };
                return Ok(Statement {
                    site: StatementSite {
                        span: self.span(start)?,
                        ..site
                    },
                    kind,
                });
            }
            if object || explicit_let {
                return Err(self.error("expected assignment"));
            }
            self.pos = target_start;
            let target = self.target(false, true)?;
            // For a member following an application (Cells(i,1).Value), target(false) keeps the
            // intermediate application while preserving Foo (x) as a parenthesized argument.
            let arguments = if self.end() || self.at("Else") {
                Vec::new()
            } else {
                self.arguments(false)?
            };
            StatementKind::Call {
                target,
                arguments,
                explicit: false,
            }
        };
        Ok(Statement {
            site: StatementSite {
                span: self.span(start)?,
                ..site
            },
            kind,
        })
    }
    /// `Open path For <mode> As #number`. Only the plain `Input`, `Output` and
    /// `Append` modes are supported; access/lock/len clauses fail closed.
    fn file_open(&mut self) -> PResult<StatementKind> {
        let path = self.expr(0)?;
        self.require("For")?;
        let mode = if self.eat("Input") {
            FileOpenMode::Input
        } else if self.eat("Output") {
            FileOpenMode::Output
        } else if self.eat("Append") {
            FileOpenMode::Append
        } else {
            return Err(self.unsupported("file open mode"));
        };
        self.require("As")?;
        self.require("#")?;
        let number = self.expr(0)?;
        if !self.end() {
            return Err(self.unsupported("file open clause"));
        }
        Ok(StatementKind::FileOpen { path, mode, number })
    }
    /// `Close #number`
    fn file_close(&mut self) -> PResult<StatementKind> {
        self.require("#")?;
        let number = self.expr(0)?;
        if !self.end() {
            return Err(self.unsupported("multiple file numbers"));
        }
        Ok(StatementKind::FileClose(number))
    }
    /// `Print #number, value`
    fn file_print(&mut self) -> PResult<StatementKind> {
        self.require("#")?;
        let number = self.expr(0)?;
        self.require(",")?;
        let value = self.expr(0)?;
        if !self.end() {
            return Err(self.unsupported("Print separator"));
        }
        Ok(StatementKind::FilePrint { number, value })
    }
    /// `Write #number, value`
    fn file_write(&mut self) -> PResult<StatementKind> {
        self.require("#")?;
        let number = self.expr(0)?;
        self.require(",")?;
        let value = self.expr(0)?;
        if !self.end() {
            return Err(self.unsupported("Write separator"));
        }
        Ok(StatementKind::FileWrite { number, value })
    }
    /// `Line Input #number, target`
    fn line_input(&mut self) -> PResult<StatementKind> {
        self.require("#")?;
        let number = self.expr(0)?;
        self.require(",")?;
        let target = self.expr(0)?;
        if !self.end() {
            return Err(self.unsupported("Line Input target"));
        }
        Ok(StatementKind::LineInput { number, target })
    }
    fn if_statement(&mut self, start: Span, mut site: StatementSite) -> PResult<Statement> {
        let condition = self.expr(0)?;
        self.require("Then")?;
        site.span = self.span(start)?;
        if self.token().kind != TokenKind::Newline && self.token().kind != TokenKind::Eof {
            let body = self.inline_body()?;
            let otherwise = if self.eat("Else") {
                self.inline_body()?
            } else {
                Vec::new()
            };
            return Ok(Statement {
                site,
                kind: StatementKind::If {
                    arms: vec![IfArm {
                        site,
                        condition,
                        body,
                    }],
                    otherwise,
                    single_line: true,
                    end: None,
                },
            });
        }
        self.boundary()?;
        let body = self.block()?;
        let mut arms = vec![IfArm {
            site,
            condition,
            body,
        }];
        while self.at("ElseIf") {
            let arm_start = self.bump().span;
            let condition = self.expr(0)?;
            self.require("Then")?;
            let arm_site = self.site(self.span(arm_start)?)?;
            self.boundary()?;
            let body = self.block()?;
            arms.push(IfArm {
                site: arm_site,
                condition,
                body,
            });
        }
        let otherwise = if self.eat("Else") {
            self.boundary()?;
            self.block()?
        } else {
            Vec::new()
        };
        let end_start = self.require("End")?.span;
        self.require("If")?;
        let end = Some(self.site(self.span(end_start)?)?);
        Ok(Statement {
            site,
            kind: StatementKind::If {
                arms,
                otherwise,
                single_line: false,
                end,
            },
        })
    }
    fn with_statement(&mut self, start: Span, mut site: StatementSite) -> PResult<Statement> {
        let receiver = self.expr(0)?;
        site.span = self.span(start)?;
        self.boundary()?;
        let body = self.block()?;
        let end_start = self.require("End")?.span;
        self.require("With")?;
        let end = self.site(self.span(end_start)?)?;
        Ok(Statement {
            site,
            kind: StatementKind::With {
                receiver,
                body,
                end,
            },
        })
    }
    fn inline_body(&mut self) -> PResult<Vec<Statement>> {
        let mut body = Vec::new();
        loop {
            if self.token().kind == TokenKind::Newline
                || self.token().kind == TokenKind::Eof
                || self.at("Else")
            {
                break;
            }
            if self.at("If") || self.at("For") {
                return Err(self.unsupported("nested inline control statement"));
            }
            body.push(self.statement()?);
            if !self.eat(":") {
                break;
            }
        }
        if body.is_empty() {
            return Err(self.error("expected inline statement"));
        }
        Ok(body)
    }
    fn for_statement(&mut self, start: Span, mut site: StatementSite) -> PResult<Statement> {
        if self.eat("Each") {
            let counter = self.name()?;
            self.require("In")?;
            let group = self.expr(0)?;
            site.span = self.span(start)?;
            self.boundary()?;
            let body = self.block()?;
            let next_start = self.require("Next")?.span;
            let next_counter = if self.end() { None } else { Some(self.name()?) };
            let next = self.site(self.span(next_start)?)?;
            return Ok(Statement {
                site,
                kind: StatementKind::ForEach(Box::new(ForEachLoop {
                    counter,
                    group,
                    body,
                    next,
                    next_counter,
                })),
            });
        }
        let counter = self.name()?;
        self.require("=")?;
        let initial = self.expr(0)?;
        self.require("To")?;
        let limit = self.expr(0)?;
        let step = if self.eat("Step") {
            Some(self.expr(0)?)
        } else {
            None
        };
        site.span = self.span(start)?;
        self.boundary()?;
        let body = self.block()?;
        let next_start = self.require("Next")?.span;
        let next_counter = if self.end() { None } else { Some(self.name()?) };
        let next = self.site(self.span(next_start)?)?;
        Ok(Statement {
            site,
            kind: StatementKind::For(Box::new(ForLoop {
                counter,
                start: initial,
                limit,
                step,
                body,
                next,
                next_counter,
            })),
        })
    }
    /// Shared parameter list for procedures and external declares.
    fn parameter_list(&mut self, parenthesized: bool) -> PResult<Vec<Parameter>> {
        let mut parameters = Vec::new();
        if parenthesized && !self.at(")") {
            loop {
                let start = self.token().span;
                let optional = self.eat("Optional");
                let by_val = self.eat("ByVal");
                let explicit_by_ref = !by_val && self.eat("ByRef");
                let param_array = self.eat("ParamArray");
                let name = self.name()?;
                let array = self.eat("(");
                if array {
                    self.require(")")?;
                }
                let ty = self.ty()?;
                let default = if self.eat("=") {
                    if !optional {
                        return Err(self.error("default requires Optional"));
                    }
                    Some(self.expr(0)?)
                } else {
                    None
                };
                parameters.push(Parameter {
                    explicit_by_ref,
                    array,
                    param_array,
                    name,
                    by_val,
                    optional,
                    ty,
                    default,
                    span: self.span(start)?,
                });
                if !self.eat(",") {
                    break;
                }
            }
        }
        if parenthesized {
            self.require(")")?;
        }
        Ok(parameters)
    }
    /// Pre-test `Do While cond ... Loop` / `Do Until cond ... Loop`, and bare
    /// `Do ... Loop`, whose body repeats until `Exit Do` leaves it. Post-test
    /// `Loop While/Until` forms fail closed in M1.
    fn do_statement(&mut self, start: Span, site: StatementSite) -> PResult<Statement> {
        let (kind, condition) = if self.eat("While") {
            (DoKind::While, Some(self.expr(0)?))
        } else if self.eat("Until") {
            (DoKind::Until, Some(self.expr(0)?))
        } else {
            (DoKind::Forever, None)
        };
        self.boundary()?;
        let body = self.block()?;
        let loop_start = self.require("Loop")?.span;
        if !self.end() && !self.at(":") && !self.at("Else") {
            return Err(self.unsupported("post-test Do loop continuation"));
        }
        let end = self.site(self.span(loop_start)?)?;
        Ok(Statement {
            site: StatementSite {
                span: self.span(start)?,
                ..site
            },
            kind: StatementKind::Do(Box::new(DoLoop {
                condition,
                body,
                kind,
                end,
            })),
        })
    }
    /// `Select Case` desugars into equality If arms: every `Case a, b` body is
    /// guarded by `subject = a Or subject = b`. VBA evaluates the subject once;
    /// M1 documents that this desugar re-evaluates it per pattern, so subjects
    /// in reviewed corpus are pure. `Case x To y` / `Case Is <op> x` fail closed.
    fn select_statement(&mut self, start: Span, site: StatementSite) -> PResult<Statement> {
        self.require("Case")?;
        let subject = self.expr(0)?;
        self.boundary()?;
        let mut arms = Vec::new();
        let mut otherwise = Vec::new();
        loop {
            if self.at("End") {
                let end_start = self.bump().span;
                self.require("Select")?;
                let end = self.site(self.span(end_start)?)?;
                let span = self.span(start)?;
                // No trailing `boundary()` here: `if_statement` and
                // `with_statement` also return with the cursor on the newline
                // after `End …`, leaving `block_inner`'s own post-statement
                // boundary to consume it. Consuming it here strands the cursor
                // on the next statement's `End` token.
                return Ok(Statement {
                    site: StatementSite { span, ..site },
                    kind: StatementKind::If {
                        arms,
                        otherwise,
                        single_line: false,
                        end: Some(end),
                    },
                });
            }
            let case_start = self.require("Case")?.span;
            if self.eat("Else") {
                otherwise = self.block()?;
                continue;
            }
            if !otherwise.is_empty() {
                return Err(self.error("Case arm after Case Else"));
            }
            let mut condition: Option<Expr> = None;
            loop {
                let pattern = self.expr(0)?;
                let end_span = pattern.span.end();
                let equality = self.expression(
                    self.source.span(subject.span.start(), end_span)?,
                    ExprKind::Binary {
                        op: "=".into(),
                        left: Box::new(subject.clone()),
                        right: Box::new(pattern),
                    },
                )?;
                condition = Some(match condition {
                    Some(previous) => self.expression(
                        self.source.span(previous.span.start(), end_span)?,
                        ExprKind::Binary {
                            op: "or".into(),
                            left: Box::new(previous),
                            right: Box::new(equality),
                        },
                    )?,
                    None => equality,
                });
                if !self.eat(",") {
                    break;
                }
            }
            let mut body = Vec::new();
            if self.at(":") {
                self.separators();
                body.push(self.statement()?);
            }
            body.extend(self.block()?);
            arms.push(IfArm {
                site: self.site(self.span(case_start)?)?,
                condition: condition.ok_or_else(|| self.error("expected Case pattern"))?,
                body,
            });
        }
    }
    /// Module-level `[Private] Declare [PtrSafe] {Function|Sub} name Lib "..."
    /// [Alias "..."] [(params)] [As type]`. M1 never loads external libraries:
    /// the procedure is recorded and compiles as a no-op body returning the
    /// type default, which corpus code already handles (`If h = 0 Then`).
    fn external_declare(
        &mut self,
        visibility: Visibility,
        declaration_start: Span,
    ) -> PResult<Procedure> {
        self.require("Declare")?;
        let ptr_safe = self.eat("PtrSafe");
        let token = self.bump();
        let kind = if token.text(self.source)?.eq_ignore_ascii_case("Function") {
            ProcedureKind::Function
        } else {
            ProcedureKind::Sub
        };
        let name = self.name()?;
        self.require("Lib")?;
        let lib = match self.expr(0)?.kind {
            ExprKind::String(value) => value,
            _ => return Err(self.error("expected library string")),
        };
        let alias = if self.eat("Alias") {
            match self.expr(0)?.kind {
                ExprKind::String(value) => Some(value),
                _ => return Err(self.error("expected alias string")),
            }
        } else {
            None
        };
        let parenthesized = self.eat("(");
        let parameters = self.parameter_list(parenthesized)?;
        let result_type = if kind == ProcedureKind::Function {
            self.ty()?
        } else {
            None
        };
        let end = self.site(self.span(declaration_start)?)?;
        Ok(Procedure {
            event: false,
            property: None,
            name,
            kind,
            visibility,
            parameters,
            result_type,
            result_array: false,
            body: Vec::new(),
            external: Some(ExternalDeclare {
                ptr_safe,
                lib,
                alias,
            }),
            span: self.span(declaration_start)?,
            end,
        })
    }
    fn expr(&mut self, min: u8) -> PResult<Expr> {
        self.nested(|p| p.expr_inner(min))
    }
    fn expr_inner(&mut self, min: u8) -> PResult<Expr> {
        let start = self.token().span;
        let mut left = if self.at("-") || self.at("+") || self.at("Not") {
            let op = self.bump().text(self.source)?.to_ascii_lowercase();
            let value = self.expr(if op == "not" { 7 } else { 14 })?;
            self.expression(
                self.span(start)?,
                ExprKind::Unary {
                    op,
                    value: Box::new(value),
                },
            )?
        } else {
            self.atom()?
        };
        // Postfix and left-associative binary chains consume syntax-tree depth too. Limit their
        // length separately so dropping/debug-printing a generated tree cannot overflow the stack.
        let mut chain = 0;
        while let Some(precedence) = binary_precedence(self.text()) {
            if precedence < min {
                break;
            }
            chain += 1;
            if chain >= MAX_NESTING {
                return Err(
                    Diagnostic::new("VBA0102", "expression chain budget exceeded")
                        .at(self.token().span),
                );
            }
            let op = self.bump().text(self.source)?.to_ascii_lowercase();
            let right = self.expr(precedence + 1)?;
            left = self.expression(
                self.source.span(left.span.start(), right.span.end())?,
                ExprKind::Binary {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                },
            )?;
        }
        Ok(left)
    }
    fn atom(&mut self) -> PResult<Expr> {
        let token = self.token().clone();
        let kind = match token.kind {
            TokenKind::Number => {
                self.bump();
                ExprKind::Number(token.text(self.source)?.into())
            }
            TokenKind::Date => {
                self.bump();
                let text = token.text(self.source)?;
                let inner = text
                    .get(1..text.len().saturating_sub(1))
                    .ok_or_else(|| self.error("invalid date literal"))?;
                ExprKind::Date(inner.into())
            }
            TokenKind::String => {
                self.bump();
                let text = token.text(self.source)?;
                let inner = text
                    .get(1..text.len().saturating_sub(1))
                    .ok_or_else(|| self.error("invalid string"))?;
                ExprKind::String(inner.replace("\"\"", "\""))
            }
            _ if self.eat("True") => ExprKind::Boolean(true),
            _ if self.eat("False") => ExprKind::Boolean(false),
            _ if self.eat("Empty") => ExprKind::Empty,
            _ if self.eat("Null") => ExprKind::Null,
            _ if self.eat("Nothing") => ExprKind::Nothing,
            _ if self.eat("New") => {
                let mut name = self.name()?;
                if self.eat(".") {
                    let member = self.name()?;
                    name.spelling.push('.');
                    name.spelling.push_str(&member.spelling);
                    name.span = self.source.span(name.span.start(), member.span.end())?;
                }
                if self.at(".") {
                    return Err(self.unsupported("deeply qualified class name"));
                }
                ExprKind::New(name)
            }
            _ if self.eat("(") => {
                let inner = self.expr(0)?;
                self.require(")")?;
                ExprKind::Parenthesized(Box::new(inner))
            }
            TokenKind::Word if !self.reserved_identifier() => {
                return self.target(true, false);
            }
            TokenKind::Symbol if self.text() == "." => {
                // A leading dot roots the chain at the innermost With receiver.
                return self.target(true, false);
            }
            _ => return Err(self.error("expected expression")),
        };
        self.expression(self.span(token.span)?, kind)
    }
    fn target(&mut self, applications: bool, stop_at_spaced_dot: bool) -> PResult<Expr> {
        let start = self.token().span;
        let mut target = if self.at(".") {
            // A leading dot roots the chain at the innermost With receiver. The
            // dot is consumed here, so the first member follows immediately.
            let dot = self.bump().span;
            let root = self.expression(self.span(dot)?, ExprKind::WithReceiver)?;
            let name = self.member_name()?;
            self.expression(
                self.span(dot)?,
                ExprKind::Member {
                    target: Box::new(root),
                    name,
                },
            )?
        } else {
            let name = self.name()?;
            let name_span = name.span;
            self.expression(name_span, ExprKind::Name(name))?
        };
        let mut chain = 0;
        loop {
            chain += 1;
            if chain >= MAX_NESTING {
                return Err(Diagnostic::new("VBA0102", "member chain budget exceeded")
                    .at(self.token().span));
            }
            // In an implicit call statement (`Print .Cells(1, 4), x`), a dot separated from the
            // leading name by whitespace begins the first with-receiver argument, not a member
            // of that name. Whitespace is insignificant in member chains, so the gap is the only
            // bounded signal available; non-call expressions keep grammar member behavior.
            if stop_at_spaced_dot && self.at(".") && self.spaced_from_previous() {
                break;
            }
            if self.eat(".") {
                let name = self.member_name()?;
                target = self.expression(
                    self.span(start)?,
                    ExprKind::Member {
                        target: Box::new(target),
                        name,
                    },
                )?;
            } else if (applications || self.application_before_member()) && self.eat("(") {
                let arguments = self.arguments(true)?;
                self.require(")")?;
                target = self.expression(
                    self.span(start)?,
                    ExprKind::Apply {
                        target: Box::new(target),
                        arguments,
                    },
                )?;
            } else {
                break;
            }
        }
        Ok(target)
    }
    /// Whether whitespace separates the current token from the previous one.
    fn spaced_from_previous(&self) -> bool {
        match self.pos.checked_sub(1).and_then(|i| self.tokens.get(i)) {
            Some(prev) => prev.span.end() < self.token().span.start(),
            None => false,
        }
    }
    fn application_before_member(&self) -> bool {
        if !self.at("(") {
            return false;
        }
        let mut depth = 0usize;
        for (i, token) in self.tokens.iter().enumerate().skip(self.pos) {
            let text = token.text(self.source).unwrap_or_default();
            if text == "(" {
                depth += 1;
            }
            if text == ")" {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return self
                        .tokens
                        .get(i + 1)
                        .and_then(|t| t.text(self.source).ok())
                        == Some(".");
                }
            }
            if matches!(token.kind, TokenKind::Newline | TokenKind::Eof) {
                break;
            }
        }
        false
    }
    fn arguments(&mut self, parenthesized: bool) -> PResult<Vec<Argument>> {
        let mut args = Vec::new();
        if parenthesized && self.at(")") {
            return Ok(args);
        }
        loop {
            if args.len() >= 256 {
                return Err(
                    Diagnostic::new("VBA0102", "argument budget exceeded").at(self.token().span)
                );
            }
            let start = self.token().span;
            let name = if self.token().kind == TokenKind::Word && self.look(1, ":=") {
                // Argument labels, like member names after '.', may be reserved words.
                let name = self.member_name()?;
                self.require(":=")?;
                Some(name)
            } else {
                None
            };
            let omitted = self.at(",")
                || (parenthesized && self.at(")"))
                || (!parenthesized && (self.end() || self.at("Else")));
            if omitted && name.is_some() {
                return Err(self.error("named argument requires expression"));
            }
            let value = if omitted { None } else { Some(self.expr(0)?) };
            let span = if value.is_none() {
                self.source.span(start.start(), start.start())?
            } else {
                self.span(start)?
            };
            args.push(Argument { name, value, span });
            if !self.eat(",") {
                break;
            }
        }
        Ok(args)
    }
}
fn assignable(expr: &Expr) -> bool {
    matches!(
        expr.kind,
        ExprKind::Name(_) | ExprKind::Member { .. } | ExprKind::Apply { .. }
    )
}
fn binary_precedence(text: &str) -> Option<u8> {
    Some(match text.to_ascii_lowercase().as_str() {
        "imp" => 1,
        "eqv" => 2,
        "xor" => 3,
        "or" => 4,
        "and" => 5,
        "=" | "<>" | "<" | "<=" | ">" | ">=" | "is" | "like" => 7,
        "&" => 8,
        "+" | "-" => 9,
        "mod" => 10,
        "\\" => 11,
        "*" | "/" => 12,
        "^" => 15,
        _ => return None,
    })
}
fn reserved(text: &str) -> bool {
    matches!(
        text.to_ascii_lowercase().as_str(),
        "if" | "then"
            | "else"
            | "elseif"
            | "end"
            | "for"
            | "each"
            | "in"
            | "to"
            | "step"
            | "next"
            | "sub"
            | "function"
            | "property"
            | "dim"
            | "const"
            | "public"
            | "private"
            | "friend"
            | "static"
            | "as"
            | "new"
            | "byval"
            | "byref"
            | "optional"
            | "paramarray"
            | "option"
            | "attribute"
            | "call"
            | "let"
            | "set"
            | "exit"
            | "stop"
            | "true"
            | "false"
            | "empty"
            | "null"
            | "nothing"
            | "and"
            | "or"
            | "xor"
            | "eqv"
            | "imp"
            | "not"
            | "mod"
            | "is"
            | "like"
            | "select"
            | "case"
            | "do"
            | "loop"
            | "while"
            | "wend"
            | "until"
            | "with"
            | "goto"
            | "gosub"
            | "return"
            | "on"
            | "error"
            | "resume"
            | "redim"
            | "erase"
            | "declare"
            | "event"
            | "raiseevent"
            | "implements"
            | "type"
            | "enum"
            | "open"
            | "close"
            | "print"
            | "input"
            | "line"
            | "write"
            | "get"
            | "put"
            | "seek"
            | "lock"
            | "unlock"
            | "kill"
            | "randomize"
            | "load"
            | "unload"
    )
}
