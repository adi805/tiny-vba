use crate::Token;
use vba_diagnostics::{SourceFile, Span, StatementId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModuleKind {
    Document,
    Standard,
    Class,
}
#[derive(Clone, Debug)]
pub struct Module {
    pub source: SourceFile,
    /// All tokens, including whitespace, comments and physical continuations.
    pub tokens: Vec<Token>,
    pub kind: ModuleKind,
    pub attributes: Vec<Attribute>,
    /// Recognized class-export envelope, separate from authored VBA.
    pub export_header: Option<Span>,
    pub options: Vec<ModuleOption>,
    pub declarations: Vec<Declaration>,
    /// Module-level `Type ... End Type` records, in source order.
    pub types: Vec<RecordType>,
    pub procedures: Vec<Procedure>,
}
/// Outcome of an `As` clause: the nominal type plus the modifiers attached to it.
#[derive(Clone, Debug, Default)]
pub struct TypeClause {
    pub name: Option<Name>,
    pub auto_new: bool,
    /// The VBA `As Type()` suffix: an array of the named type, not the type itself.
    pub array: bool,
}
/// One field of a user-defined type: `nik As String`, `batas(1 To 3) As Long`.
#[derive(Clone, Debug)]
pub struct RecordField {
    pub name: Name,
    pub dimensions: Option<Vec<(Expr, Expr)>>,
    pub ty: Name,
    pub span: Span,
}
/// A module-level user-defined type. Field order is semantic: VBA copies and
/// initializes records field-wise, and Office exposes that order.
#[derive(Clone, Debug)]
pub struct RecordType {
    pub visibility: Visibility,
    pub name: Name,
    pub fields: Vec<RecordField>,
    pub span: Span,
}
#[derive(Clone, Debug)]
pub struct Name {
    pub spelling: String,
    pub span: Span,
}
impl Name {
    pub fn key(&self) -> String {
        self.spelling.to_ascii_lowercase()
    }
}
#[derive(Clone, Debug)]
pub struct Attribute {
    pub owner: AttributeOwner,
    pub additional_values: Vec<Expr>,
    pub path: Vec<Name>,
    pub value: Expr,
    pub span: Span,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttributeOwner {
    Module,
    Member(String),
}
#[derive(Clone, Debug)]
pub enum ModuleOption {
    Explicit(Span),
    Base { value: u8, span: Span },
    Compare { text: bool, span: Span },
    Private(Span),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    Default,
    Public,
    Private,
    Friend,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcedureKind {
    Sub,
    Function,
}
#[derive(Clone, Debug)]
pub enum PropertyKind {
    Get,
    Let,
    Set,
}
#[derive(Clone, Debug)]
pub struct Procedure {
    pub event: bool,
    pub property: Option<PropertyKind>,
    pub name: Name,
    pub kind: ProcedureKind,
    pub visibility: Visibility,
    pub parameters: Vec<Parameter>,
    pub result_type: Option<Name>,
    /// True when the result is declared `As Type()`: an array of the type.
    pub result_array: bool,
    pub body: Vec<Statement>,
    /// Set for module-level `Declare` procedures: M1 compiles them as no-op
    /// bodies returning the type default; external libraries are not loaded.
    pub external: Option<ExternalDeclare>,
    pub span: Span,
    pub end: StatementSite,
}
#[derive(Clone, Debug)]
pub struct ExternalDeclare {
    pub ptr_safe: bool,
    pub lib: String,
    pub alias: Option<String>,
}
#[derive(Clone, Debug)]
pub struct Parameter {
    pub explicit_by_ref: bool,
    pub array: bool,
    pub param_array: bool,
    pub name: Name,
    pub by_val: bool,
    pub optional: bool,
    pub ty: Option<Name>,
    pub default: Option<Expr>,
    pub span: Span,
}
#[derive(Clone, Debug)]
pub struct Declaration {
    pub auto_new: bool,
    pub with_events: bool,
    pub dimensions: Option<Vec<(Expr, Expr)>>,
    pub persistent: bool,
    pub name: Name,
    pub ty: Option<Name>,
    pub constant: Option<Expr>,
    pub visibility: Visibility,
    pub span: Span,
}
#[derive(Clone, Copy, Debug)]
pub struct StatementSite {
    pub id: StatementId,
    pub span: Span,
}
#[derive(Clone, Debug)]
pub struct Statement {
    pub site: StatementSite,
    pub kind: StatementKind,
}
#[derive(Clone, Debug)]
pub enum StatementKind {
    FormLifecycle {
        target: Expr,
        unload: bool,
    },
    RaiseEvent {
        name: Name,
        arguments: Vec<Argument>,
    },
    ReDim {
        name: Name,
        dimensions: Vec<(Expr, Expr)>,
        ty: Option<Name>,
        preserve: bool,
    },
    Erase(Name),
    Label(String),
    GoTo(String),
    OnError {
        target: Option<String>,
        resume_next: bool,
    },
    Resume {
        target: Option<String>,
        next: bool,
    },
    Declare(Vec<Declaration>),
    Assign {
        target: Expr,
        value: Expr,
        object: bool,
        explicit_let: bool,
    },
    Call {
        target: Expr,
        arguments: Vec<Argument>,
        explicit: bool,
    },
    If {
        arms: Vec<IfArm>,
        otherwise: Vec<Statement>,
        single_line: bool,
        end: Option<StatementSite>,
    },
    With {
        receiver: Expr,
        body: Vec<Statement>,
        end: StatementSite,
    },
    ForEach(Box<ForEachLoop>),
    For(Box<ForLoop>),
    Do(Box<DoLoop>),
    Exit(ExitKind),
    Stop,
    Randomize(Option<Expr>),
    /// `Open path For <mode> As #number`
    FileOpen {
        path: Expr,
        mode: FileOpenMode,
        number: Expr,
    },
    /// `Close #number`
    FileClose(Expr),
    /// `Print #number, value`
    FilePrint {
        number: Expr,
        value: Expr,
    },
    /// `Write #number, value`
    FileWrite {
        number: Expr,
        value: Expr,
    },
    /// `Line Input #number, target`
    LineInput {
        number: Expr,
        target: Expr,
    },
    /// `MkDir path`
    MkDir(Expr),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileOpenMode {
    Input,
    Output,
    Append,
}
#[derive(Clone, Debug)]
pub struct IfArm {
    pub site: StatementSite,
    pub condition: Expr,
    pub body: Vec<Statement>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitKind {
    Property,
    Sub,
    Function,
    For,
    Do,
}
#[derive(Clone, Debug)]
pub struct Argument {
    pub name: Option<Name>,
    pub value: Option<Expr>,
    pub span: Span,
}
#[derive(Clone, Debug)]
pub struct Expr {
    pub span: Span,
    pub kind: ExprKind,
    pub(crate) depth: usize,
}
#[derive(Clone, Debug)]
pub enum ExprKind {
    New(Name),
    Name(Name),
    Number(String),
    /// VBA date literal `#m/d/yyyy#` (text without the `#` delimiters).
    Date(String),
    String(String),
    Boolean(bool),
    Empty,
    Null,
    Nothing,
    Parenthesized(Box<Expr>),
    Unary {
        op: String,
        value: Box<Expr>,
    },
    Binary {
        op: String,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Member {
        target: Box<Expr>,
        name: Name,
    },
    /// A leading-dot expression inside a `With` block. The binder resolves this
    /// to the innermost enclosing `With` receiver; it never denotes `Me`.
    WithReceiver,
    Apply {
        target: Box<Expr>,
        arguments: Vec<Argument>,
    },
}

#[derive(Clone, Debug)]
pub struct ForEachLoop {
    pub counter: Name,
    pub group: Expr,
    pub body: Vec<Statement>,
    pub next: StatementSite,
    pub next_counter: Option<Name>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoKind {
    While,
    Until,
    /// A bare `Do ... Loop`: the body repeats until `Exit Do` leaves it.
    Forever,
}

#[derive(Clone, Debug)]
pub struct DoLoop {
    /// `None` for a bare `Do ... Loop`, which has no condition to test.
    pub condition: Option<Expr>,
    pub body: Vec<Statement>,
    pub kind: DoKind,
    pub end: StatementSite,
}

#[derive(Clone, Debug)]
pub struct ForLoop {
    pub counter: Name,
    pub start: Expr,
    pub limit: Expr,
    pub step: Option<Expr>,
    pub body: Vec<Statement>,
    pub next: StatementSite,
    pub next_counter: Option<Name>,
}

impl Expr {
    /// Construct a bounded scalar literal for source elaboration.
    pub fn integer_literal(span: Span, value: i32) -> Self {
        Self {
            span,
            kind: ExprKind::Number(value.to_string()),
            depth: 1,
        }
    }
    /// Construct a bounded string literal for source elaboration.
    pub fn string_literal(span: Span, value: &str) -> Self {
        Self {
            span,
            kind: ExprKind::String(value.to_string()),
            depth: 1,
        }
    }
}
