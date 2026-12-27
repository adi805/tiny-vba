//! Bounded source binding and M4 argument/default elaboration; no implicit host globals.
#![forbid(unsafe_code)]
use std::collections::{BTreeMap, BTreeSet};
use vba_diagnostics::{Diagnostic, Span};
use vba_syntax as ast;
use vba_values::{ScalarKind, Value, VbaString};
type Result<T> = std::result::Result<T, Diagnostic>;
const MAX_PROCEDURES: usize = 4096;
const MAX_SLOTS: usize = 4096;
#[derive(Clone, Debug)]
pub struct ClassField {
    pub auto_new: Option<String>,
    pub with_events: bool,
    pub name: String,
    pub kind: ScalarKind,
    pub nominal: Option<vba_values::NominalType>,
    pub array: Option<ScalarKind>,
    pub bounds: Vec<(i32, i32)>,
    pub public: bool,
}
#[derive(Clone, Debug)]
pub struct Class {
    pub document: bool,
    pub predeclared: bool,
    pub module: usize,
    pub name: String,
    pub fields: Vec<ClassField>,
}
#[derive(Clone, Debug)]
pub struct BoundProgram {
    pub classes: Vec<Class>,
    pub modules: Vec<ast::Module>,
    pub procedures: Vec<BoundProcedure>,
    pub entry: usize,
}
#[derive(Clone, Debug)]
pub struct BoundParameter {
    pub nominal: Option<vba_values::NominalType>,
    pub array: Option<ScalarKind>,
    pub param_array: bool,
    pub name: String,
    pub kind: ScalarKind,
    pub by_val: bool,
    pub optional: bool,
    pub default: Option<Value>,
    pub span: Span,
}
#[derive(Clone, Debug)]
pub struct BoundLocal {
    pub auto_new: Option<String>,
    pub field: Option<u32>,
    pub receiver: bool,
    pub nominal: Option<vba_values::NominalType>,
    pub host_root: bool,
    pub persistent: Option<String>,
    pub array: Option<ScalarKind>,
    pub name: String,
    pub kind: ScalarKind,
    pub span: Span,
    pub parameter: bool,
    pub result: bool,
    /// Hidden helper slot (a `With` receiver); never shown as a debugger local.
    pub synthetic: bool,
}
#[derive(Clone, Debug)]
pub struct Signature {
    pub event: bool,
    pub property: Option<ast::PropertyKind>,
    pub nominal_result: Option<vba_values::NominalType>,
    pub module: usize,
    pub name: String,
    pub kind: ast::ProcedureKind,
    pub visibility: ast::Visibility,
    pub parameters: Vec<BoundParameter>,
    pub result: Option<ScalarKind>,
    pub span: Span,
}
#[derive(Clone, Debug)]
pub struct BoundProcedure {
    pub signature: Signature,
    pub locals: Vec<BoundLocal>,
    pub body: Vec<Statement>,
    pub end: ast::StatementSite,
}
#[derive(Clone, Debug)]
pub struct Expr {
    pub span: Span,
    pub kind: ExprKind,
}
#[derive(Clone, Copy, Debug)]
pub enum ForeignKind {
    DefaultGet,
    DefaultLet,
    DefaultSet,
    Enumerate,
    ValueGet,
    InspectGet,
    AssignValue,
    ArgumentGet,
    EnumerateObjects,
    Call,
    Get,
    Let,
    Set,
}
#[derive(Clone, Debug)]
pub struct ForeignArgument {
    pub reference: bool,
    pub name: Option<String>,
    pub value: Option<Expr>,
}
#[derive(Clone, Debug)]
pub enum ExprKind {
    DefaultInstance(usize),
    New(usize),
    Element {
        slot: usize,
        indices: Vec<Expr>,
        kind: ScalarKind,
    },
    ErrField(String),
    Intrinsic {
        function: vba_values::Intrinsic,
        arguments: Vec<Expr>,
        plan: Option<IntrinsicCallPlan>,
    },
    Foreign {
        target: Box<Expr>,
        kind: ForeignKind,
        member: String,
        arguments: Vec<ForeignArgument>,
    },
    Constant(Value),
    Local(usize),
    Unary {
        op: String,
        value: Box<Expr>,
    },
    Binary {
        op: String,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Call {
        procedure: usize,
        arguments: Vec<Argument>,
    },
}
#[derive(Clone, Debug)]
pub struct IntrinsicCallPlan {
    /// Declaration-order argument slots; the expressions themselves remain in
    /// source evaluation order in `ExprKind::Intrinsic::arguments`.
    pub bindings: Vec<vba_values::IntrinsicArgumentBinding>,
    pub argument_modes: Vec<vba_values::IntrinsicArgumentMode>,
    pub return_variant: vba_values::IntrinsicReturn,
}
#[derive(Clone, Debug)]
pub enum Argument {
    DefaultReference {
        value: Expr,
        kind: ScalarKind,
        nominal: Option<vba_values::NominalType>,
    },
    CapturedReference(usize),
    Element {
        slot: usize,
        indices: Vec<Expr>,
        kind: ScalarKind,
    },
    Mapped {
        parameter: usize,
        argument: Box<Argument>,
    },
    Temporary {
        nominal: Option<vba_values::NominalType>,
        value: Expr,
        kind: ScalarKind,
    },
    Value(Expr),
    Reference(usize),
}
#[derive(Clone, Debug)]
pub struct Statement {
    pub site: ast::StatementSite,
    pub kind: StatementKind,
}
#[derive(Clone, Debug)]
pub struct IfArm {
    pub site: ast::StatementSite,
    pub condition: Expr,
    pub body: Vec<Statement>,
}
#[derive(Clone, Debug)]
pub enum StatementKind {
    ArrayInit {
        slot: usize,
        kind: ScalarKind,
        dimensions: Vec<(Expr, Expr)>,
        dynamic: bool,
    },
    ReDim {
        slot: usize,
        dimensions: Vec<(Expr, Expr)>,
        preserve: bool,
    },
    Erase(usize),
    ElementAssign {
        slot: usize,
        indices: Vec<Expr>,
        kind: ScalarKind,
        value: Expr,
        object: bool,
    },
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
    ErrClear,
    ErrRaise(Vec<Expr>),
    Foreign(Expr),
    Declare,
    Assign {
        slot: usize,
        value: Expr,
        object: bool,
    },
    Call {
        procedure: usize,
        arguments: Vec<Argument>,
    },
    If {
        arms: Vec<IfArm>,
        otherwise: Vec<Statement>,
        end: Option<ast::StatementSite>,
    },
    ForEach {
        counter: usize,
        group: Expr,
        body: Vec<Statement>,
        next: ast::StatementSite,
    },
    For {
        counter: usize,
        start: Expr,
        limit: Expr,
        step: Box<Expr>,
        body: Vec<Statement>,
        next: ast::StatementSite,
    },
    Do {
        condition: Option<Expr>,
        body: Vec<Statement>,
        kind: ast::DoKind,
        end: ast::StatementSite,
    },
    Exit(ast::ExitKind),
    Stop,
}
fn err(message: impl Into<String>, span: Span) -> Diagnostic {
    Diagnostic::new("VBA0110", message).at(span)
}
fn unsupported(feature: &str, span: Span) -> Diagnostic {
    Diagnostic::unsupported(feature).at(span)
}
fn limit(span: Span) -> Diagnostic {
    Diagnostic::new("VBA0111", "binding resource limit").at(span)
}
fn push<T>(v: &mut Vec<T>, item: T, span: Span) -> Result<()> {
    v.try_reserve(1).map_err(|_| limit(span))?;
    v.push(item);
    Ok(())
}
fn kind(
    ty: Option<&ast::Name>,
    name: &ast::Name,
    references: &vba_foreign::ReferenceSet,
) -> Result<ScalarKind> {
    if name
        .spelling
        .chars()
        .last()
        .is_some_and(|c| "%&^!#@$".contains(c))
    {
        return Err(unsupported("identifier type suffix binding", name.span));
    }
    let Some(ty) = ty else {
        return Ok(ScalarKind::Variant);
    };
    if ty.spelling.eq_ignore_ascii_case("LongPtr") {
        // 64-bit Office pointer width; M1 stores it as Long. Handles in reviewed
        // corpus are only compared against 0 and passed to external declares.
        return Ok(ScalarKind::Long);
    }
    if let Some(kind) = ScalarKind::ALL
        .into_iter()
        .find(|k| format!("{k:?}").eq_ignore_ascii_case(&ty.spelling))
    {
        return Ok(kind);
    }
    references
        .declared_kind(&ty.spelling)
        .map_err(|d| d.at(ty.span))?
        .or_else(|| vba_library_enum(&ty.spelling))
        .ok_or_else(|| {
            Diagnostic::new(
                "VBA0132",
                format!("declared type not defined: {}", ty.spelling),
            )
            .at(ty.span)
        })
}
/// VBA library enums are Long. Like intrinsic constants, they are fallbacks
/// after referenced library types.
fn vba_library_enum(name: &str) -> Option<ScalarKind> {
    ["VbMsgBoxStyle", "VbMsgBoxResult"]
        .iter()
        .any(|enumeration| enumeration.eq_ignore_ascii_case(name))
        .then_some(ScalarKind::Long)
}
fn nominal(
    ty: Option<&ast::Name>,
    references: &vba_foreign::ReferenceSet,
) -> Result<Option<vba_values::NominalType>> {
    let Some(ty) = ty else {
        return Ok(None);
    };
    if ScalarKind::ALL
        .iter()
        .any(|kind| format!("{kind:?}").eq_ignore_ascii_case(&ty.spelling))
    {
        return Ok(None);
    }
    references
        .object_type(&ty.spelling)
        .map_err(|d| d.at(ty.span))
}
// Logical binding payload is bounded independently of the verifier. Fixed 256-byte node
// charges cover owned AST/bound-node cells; UTF-16 buffers and source/token copies add payload.
struct Budget {
    bytes: usize,
    work: usize,
}
impl Budget {
    fn charge(&mut self, bytes: usize, span: Span) -> Result<()> {
        self.bytes = self.bytes.checked_add(bytes).ok_or_else(|| limit(span))?;
        self.work = self.work.checked_add(1).ok_or_else(|| limit(span))?;
        if self.bytes > 64 * 1024 * 1024 || self.work > 1_048_576 {
            return Err(limit(span));
        }
        Ok(())
    }
}
fn payload(value: &Value) -> usize {
    match value {
        Value::String(s) => s.units().len() * 2,
        _ => 16,
    }
}
enum Node<'a> {
    Expr(&'a ast::Expr),
    Statement(&'a ast::Statement),
}
fn preflight(module: &ast::Module, budget: &mut Budget) -> Result<()> {
    let span = module.source.span(0, module.source.text().len() as u32)?;
    budget.charge(module.source.text().len(), span)?;
    budget.charge(
        module
            .tokens
            .len()
            .checked_mul(64)
            .ok_or_else(|| limit(span))?,
        span,
    )?;
    let mut pending = Vec::new();
    for d in &module.declarations {
        if let Some(bounds) = &d.dimensions {
            for (lower, upper) in bounds {
                push(&mut pending, (Node::Expr(lower), 0), span)?;
                push(&mut pending, (Node::Expr(upper), 0), span)?;
            }
        }
        if let Some(e) = &d.constant {
            push(&mut pending, (Node::Expr(e), 0usize), span)?;
        }
    }
    for proc in &module.procedures {
        budget.charge(256, proc.span)?;
        for p in &proc.parameters {
            budget.charge(256, p.span)?;
            if let Some(e) = &p.default {
                push(&mut pending, (Node::Expr(e), 0), span)?;
            }
        }
        for st in &proc.body {
            push(&mut pending, (Node::Statement(st), 0), span)?;
        }
    }
    while let Some((node, depth)) = pending.pop() {
        if depth > 64 {
            return Err(limit(span));
        }
        budget.charge(256, span)?;
        match node {
            Node::Expr(expr) => match &expr.kind {
                ast::ExprKind::String(s) => budget.charge(
                    s.len().checked_mul(4).ok_or_else(|| limit(span))?,
                    expr.span,
                )?,
                ast::ExprKind::Parenthesized(e) | ast::ExprKind::Unary { value: e, .. } => {
                    push(&mut pending, (Node::Expr(e), depth + 1), span)?
                }
                ast::ExprKind::Binary { left, right, .. } => {
                    push(&mut pending, (Node::Expr(left), depth + 1), span)?;
                    push(&mut pending, (Node::Expr(right), depth + 1), span)?;
                }
                ast::ExprKind::Member { target, .. } => {
                    push(&mut pending, (Node::Expr(target), depth + 1), span)?
                }
                ast::ExprKind::Apply { target, arguments } => {
                    push(&mut pending, (Node::Expr(target), depth + 1), span)?;
                    for arg in arguments {
                        if let Some(e) = &arg.value {
                            push(&mut pending, (Node::Expr(e), depth + 1), span)?;
                        }
                    }
                }
                _ => (),
            },
            Node::Statement(statement) => match &statement.kind {
                ast::StatementKind::ReDim { dimensions, .. } => {
                    for (lower, upper) in dimensions {
                        push(&mut pending, (Node::Expr(lower), depth + 1), span)?;
                        push(&mut pending, (Node::Expr(upper), depth + 1), span)?;
                    }
                }
                ast::StatementKind::Declare(ds) => {
                    for d in ds {
                        budget.charge(256, d.span)?;
                        if let Some(bounds) = &d.dimensions {
                            for (lower, upper) in bounds {
                                push(&mut pending, (Node::Expr(lower), depth + 1), span)?;
                                push(&mut pending, (Node::Expr(upper), depth + 1), span)?;
                            }
                        }
                        if let Some(e) = &d.constant {
                            push(&mut pending, (Node::Expr(e), depth + 1), span)?;
                        }
                    }
                }
                ast::StatementKind::FormLifecycle { target, .. } => {
                    push(&mut pending, (Node::Expr(target), depth + 1), span)?;
                }
                ast::StatementKind::Assign { target, value, .. } => {
                    push(&mut pending, (Node::Expr(target), depth + 1), span)?;
                    push(&mut pending, (Node::Expr(value), depth + 1), span)?;
                }
                ast::StatementKind::RaiseEvent { arguments, .. } => {
                    for arg in arguments {
                        if let Some(e) = &arg.value {
                            push(&mut pending, (Node::Expr(e), depth + 1), span)?;
                        }
                    }
                }
                ast::StatementKind::Call {
                    target, arguments, ..
                } => {
                    push(&mut pending, (Node::Expr(target), depth + 1), span)?;
                    for arg in arguments {
                        if let Some(e) = &arg.value {
                            push(&mut pending, (Node::Expr(e), depth + 1), span)?;
                        }
                    }
                }
                ast::StatementKind::If {
                    arms, otherwise, ..
                } => {
                    for arm in arms {
                        push(&mut pending, (Node::Expr(&arm.condition), depth + 1), span)?;
                        for st in &arm.body {
                            push(&mut pending, (Node::Statement(st), depth + 1), span)?;
                        }
                    }
                    for st in otherwise {
                        push(&mut pending, (Node::Statement(st), depth + 1), span)?;
                    }
                }
                ast::StatementKind::ForEach(f) => {
                    push(&mut pending, (Node::Expr(&f.group), depth + 1), span)?;
                    for st in &f.body {
                        push(&mut pending, (Node::Statement(st), depth + 1), span)?;
                    }
                }
                ast::StatementKind::For(f) => {
                    push(&mut pending, (Node::Expr(&f.start), depth + 1), span)?;
                    push(&mut pending, (Node::Expr(&f.limit), depth + 1), span)?;
                    if let Some(e) = &f.step {
                        push(&mut pending, (Node::Expr(e), depth + 1), span)?;
                    }
                    for st in &f.body {
                        push(&mut pending, (Node::Statement(st), depth + 1), span)?;
                    }
                }
                ast::StatementKind::FileOpen { path, number, .. } => {
                    push(&mut pending, (Node::Expr(path), depth + 1), span)?;
                    push(&mut pending, (Node::Expr(number), depth + 1), span)?;
                }
                ast::StatementKind::FileClose(number) | ast::StatementKind::MkDir(number) => {
                    push(&mut pending, (Node::Expr(number), depth + 1), span)?;
                }
                ast::StatementKind::FilePrint { number, value }
                | ast::StatementKind::FileWrite { number, value } => {
                    push(&mut pending, (Node::Expr(number), depth + 1), span)?;
                    push(&mut pending, (Node::Expr(value), depth + 1), span)?;
                }
                ast::StatementKind::LineInput { number, target } => {
                    push(&mut pending, (Node::Expr(number), depth + 1), span)?;
                    push(&mut pending, (Node::Expr(target), depth + 1), span)?;
                }
                _ => (),
            },
        }
    }
    Ok(())
}
/// Bind syntax-validated source snapshots, preserving ordered module/procedure identity.
/// `entry` is an unqualified unique procedure name; cross-module calls honor visibility.
pub fn bind(parsed: &[ast::ParseResult], entry: &str) -> Result<BoundProgram> {
    bind_with_imports(parsed, entry, &[])
}
pub fn bind_with_imports(
    parsed: &[ast::ParseResult],
    entry: &str,
    imports: &[vba_foreign::Import],
) -> Result<BoundProgram> {
    bind_with_references(
        parsed,
        entry,
        imports,
        &vba_foreign::ReferenceSet::default(),
        &BTreeMap::new(),
    )
}
pub fn bind_with_references(
    parsed: &[ast::ParseResult],
    entry: &str,
    imports: &[vba_foreign::Import],
    references: &vba_foreign::ReferenceSet,
    document_members: &BTreeMap<String, Vec<String>>,
) -> Result<BoundProgram> {
    bind_with_procedure_aliases(
        parsed,
        entry,
        imports,
        references,
        document_members,
        &BTreeMap::new(),
    )
}
/// Explicit embedding-owned library function names mapped to ordinary source procedures.
pub fn bind_with_procedure_aliases(
    parsed: &[ast::ParseResult],
    entry: &str,
    imports: &[vba_foreign::Import],
    references: &vba_foreign::ReferenceSet,
    document_members: &BTreeMap<String, Vec<String>>,
    procedure_aliases: &BTreeMap<String, (String, String)>,
) -> Result<BoundProgram> {
    bind_with_generated_code(
        parsed,
        entry,
        imports,
        references,
        document_members,
        procedure_aliases,
        &BTreeMap::new(),
    )
}
/// As [`bind_with_procedure_aliases`], with embedding-generated code identified by
/// source and the byte offset where it starts (0 for a wholly generated source).
/// A generated procedure's frame aliases only the module variables it names, so
/// host glue that grows with a form's controls does not copy every field into
/// every frame. Authored procedures keep aliases for all module variables, so
/// Locals, watches and declaration checks are unchanged.
pub fn bind_with_generated_code(
    parsed: &[ast::ParseResult],
    entry: &str,
    imports: &[vba_foreign::Import],
    references: &vba_foreign::ReferenceSet,
    document_members: &BTreeMap<String, Vec<String>>,
    procedure_aliases: &BTreeMap<String, (String, String)>,
    generated_code: &BTreeMap<vba_diagnostics::SourceId, u32>,
) -> Result<BoundProgram> {
    if generated_code.len() > 256 {
        return Err(Diagnostic::new("VBA0111", "source count limit"));
    }
    vba_foreign::validate_imports(imports)?;
    if parsed.is_empty() || parsed.len() > 256 {
        return Err(Diagnostic::new("VBA0111", "source count limit"));
    }
    for parsed in parsed {
        let mut default_member: Option<String> = None;
        let mut enumerator: Option<String> = None;
        for attribute in &parsed.module.attributes {
            let key = attribute
                .path
                .last()
                .map(|name| name.key())
                .unwrap_or_default();
            if matches!(key.as_str(), "vb_creatable" | "vb_globalnamespace")
                && matches!(attribute.value.kind, ast::ExprKind::Boolean(true))
            {
                return Err(unsupported(
                    "source-project creatability/global namespace attributes",
                    attribute.span,
                ));
            }
            if matches!(key.as_str(), "vb_usermemid" | "vb_varusermemid") {
                let id = ast::attribute_integer(attribute)
                    .ok_or_else(|| err("invalid member ID", attribute.span))?;
                if id == -4 {
                    let owner = attribute.path.first().map(|n| n.key()).unwrap_or_default();
                    let valid = parsed.module.kind != ast::ModuleKind::Standard
                        && key == "vb_usermemid"
                        && parsed.module.procedures.iter().any(|p| {
                            p.name.key() == owner
                                && p.visibility != ast::Visibility::Private
                                && p.parameters.is_empty()
                                && (matches!(p.property, Some(ast::PropertyKind::Get))
                                    || p.kind == ast::ProcedureKind::Function)
                                && kind(p.result_type.as_ref(), &p.name, references)
                                    .is_ok_and(|kind| kind == ScalarKind::Object)
                        });
                    if !valid {
                        return Err(unsupported(
                            "enumerator requires a public zero-argument Object function/getter",
                            attribute.span,
                        ));
                    }
                    if enumerator.as_ref().is_some_and(|name| name != &owner) {
                        return Err(err("multiple enumerators", attribute.span));
                    }
                    enumerator = Some(owner);
                }
                if id == 0 {
                    let owner = attribute
                        .path
                        .first()
                        .map(|name| name.spelling.as_str())
                        .unwrap_or_default();
                    if key == "vb_varusermemid"
                        || !parsed.module.procedures.iter().any(|procedure| {
                            procedure.name.spelling.eq_ignore_ascii_case(owner)
                                && procedure.visibility != ast::Visibility::Private
                                && (matches!(procedure.property, Some(ast::PropertyKind::Get))
                                    || procedure.property.is_none()
                                        && procedure.kind == ast::ProcedureKind::Function)
                        })
                    {
                        return Err(unsupported(
                            "default-member attributes require a public Property Get or function",
                            attribute.span,
                        ));
                    }
                    let target = attribute
                        .path
                        .first()
                        .map(|name| name.key())
                        .ok_or_else(|| err("missing default-member target", attribute.span))?;
                    if default_member.as_ref().is_some_and(|name| name != &target) {
                        return Err(err("multiple default members", attribute.span));
                    }
                    default_member = Some(target);
                }
                if id == 0 && parsed.module.kind == ast::ModuleKind::Standard {
                    return Err(unsupported(
                        "default-member attribute on a standard module",
                        attribute.span,
                    ));
                }
            }
        }
    }
    let mut libraries = references.libraries().to_vec();
    let class_names = parsed
        .iter()
        .filter(|p| p.module.kind != ast::ModuleKind::Standard)
        .map(|p| module_name(&p.module))
        .collect::<Vec<_>>();
    if !class_names.is_empty()
        && libraries
            .iter()
            .any(|l| l.name.eq_ignore_ascii_case("VBAProject"))
    {
        return Err(Diagnostic::new(
            "VBA0110",
            "VBAProject is reserved for project-local classes",
        ));
    }
    if !class_names.is_empty() {
        libraries.insert(
            0,
            vba_foreign::ReferenceLibrary {
                name: "VBAProject".into(),
                version: "1".into(),
                available: true,
                types: class_names
                    .iter()
                    .map(|n| vba_foreign::ReferenceType {
                        name: n.clone(),
                        kind: vba_foreign::ReferenceTypeKind::Object,
                    })
                    .collect(),
                constants: vec![],
            },
        );
    }
    let project_references = vba_foreign::ReferenceSet::new(libraries)?;
    let references = &project_references;
    let mut classes = Vec::new();
    if parsed.is_empty() || parsed.len() > 256 {
        return Err(Diagnostic::new("VBA0111", "source count limit"));
    }
    let mut budget = Budget { bytes: 0, work: 0 };
    for result in parsed {
        preflight(&result.module, &mut budget)?;
    }
    let mut modules = Vec::new();
    let mut signatures = Vec::new();
    let mut syntax = Vec::new();
    let mut module_constants = Vec::new();
    // `Public Const` of standard modules, by name: (module, value). Other
    // modules' Private and default (Private) constants are not visible.
    let mut exported_constants = BTreeMap::<String, Vec<(usize, Value)>>::new();
    let mut total_source = 0usize;
    let mut source_ids = BTreeSet::new();
    let mut procedure_names = BTreeSet::new();
    for (mi, result) in parsed.iter().enumerate() {
        if !result.syntax_valid() {
            return Err(result
                .diagnostics
                .first()
                .cloned()
                .unwrap_or_else(|| Diagnostic::new("VBA0110", "invalid syntax tree")));
        }
        let module = &result.module;
        let source_span = module.source.span(0, module.source.text().len() as u32)?;
        total_source = total_source
            .checked_add(module.source.text().len())
            .ok_or_else(|| limit(source_span))?;
        if total_source > 16 * 1024 * 1024 || !source_ids.insert(module.source.id().0) {
            return Err(err(
                "source budget or duplicate source identity",
                source_span,
            ));
        }
        let mut constants = BTreeMap::new();
        let mut base_seen = false;
        for option in &module.options {
            if let ast::ModuleOption::Base { span, .. } = option {
                if base_seen {
                    return Err(err("duplicate Option Base", *span));
                }
                base_seen = true;
            }
        }
        let mut declaration_names = BTreeSet::new();
        for declaration in &module.declarations {
            if module.kind != ast::ModuleKind::Standard
                && declaration.visibility == ast::Visibility::Public
                && (declaration.constant.is_some() || declaration.dimensions.is_some())
            {
                return Err(err(
                    "object modules cannot expose Public constants or arrays; use a property procedure",
                    declaration.span,
                ));
            }
            if declaration.with_events && module.kind == ast::ModuleKind::Standard {
                return Err(err(
                    "WithEvents requires a class or document module",
                    declaration.span,
                ));
            }
            if module.kind != ast::ModuleKind::Standard
                && declaration.name.spelling.eq_ignore_ascii_case("Me")
            {
                return Err(err(
                    "Me is reserved for the instance receiver",
                    declaration.span,
                ));
            }
            if !declaration_names.insert(declaration.name.key()) {
                return Err(err("duplicate module declaration", declaration.span));
            }
            kind(None, &declaration.name, references)?;
            let Some(value) = declaration.constant.as_ref() else {
                continue;
            };
            if nominal(declaration.ty.as_ref(), references)?.is_some() {
                return Err(err(
                    "object constant declaration is invalid",
                    declaration.span,
                ));
            }
            let value = literal(value, references, Some(&constants))?;
            let value = if declaration.ty.is_some() {
                vba_runtime::bind(
                    kind(declaration.ty.as_ref(), &declaration.name, references)?,
                    &value,
                )
                .map_err(|_| err("invalid typed constant", declaration.span))?
            } else {
                value
            };
            if module.kind == ast::ModuleKind::Standard
                && declaration.visibility == ast::Visibility::Public
            {
                budget.charge(256 + payload(&value), declaration.span)?;
                exported_constants
                    .entry(declaration.name.key())
                    .or_default()
                    .push((mi, value.clone()));
            }
            let symbol = Symbol::Constant(value);
            if constants.insert(declaration.name.key(), symbol).is_some() {
                return Err(err("duplicate module declaration", declaration.span));
            }
        }
        if module.kind != ast::ModuleKind::Standard {
            let mut fields = Vec::new();
            for d in &module.declarations {
                if d.constant.is_some() {
                    continue;
                }
                if fields.len() >= MAX_SLOTS {
                    return Err(limit(d.span));
                }
                if d.name.spelling.eq_ignore_ascii_case("Me") {
                    return Err(err("Me is reserved for the instance receiver", d.span));
                }
                budget.charge(1024 + d.name.spelling.len(), d.span)?;
                if d.with_events
                    && (d.dimensions.is_some() || nominal(d.ty.as_ref(), references)?.is_none())
                {
                    return Err(unsupported(
                        "WithEvents requires a scalar nominal object type",
                        d.span,
                    ));
                }
                let element = kind(d.ty.as_ref(), &d.name, references)?;
                let mut bounds = Vec::new();
                if let Some(dimensions) = &d.dimensions {
                    for (lower, upper) in dimensions {
                        let index = |e: &ast::Expr| -> Result<i32> {
                            let v = literal(e, references, Some(&constants))?;
                            let Value::Long(n) = vba_runtime::bind(ScalarKind::Long, &v)
                                .map_err(|_| err("class array bound", e.span))?
                            else {
                                return Err(err("class array bound", e.span));
                            };
                            Ok(n)
                        };
                        let lower = if lower.span == upper.span
                            && matches!(&lower.kind,ast::ExprKind::Number(n) if n=="0")
                        {
                            i32::from(
                                module
                                    .options
                                    .iter()
                                    .find_map(|o| {
                                        if let ast::ModuleOption::Base { value, .. } = o {
                                            Some(*value)
                                        } else {
                                            None
                                        }
                                    })
                                    .unwrap_or(0),
                            )
                        } else {
                            index(lower)?
                        };
                        bounds.push((lower, index(upper)?));
                    }
                }
                fields.push(ClassField {
                    auto_new: auto_new_type(d, references)?,
                    with_events: d.with_events,
                    name: d.name.spelling.clone(),
                    kind: if d.dimensions.is_some() {
                        ScalarKind::Variant
                    } else {
                        element
                    },
                    nominal: nominal(d.ty.as_ref(), references)?,
                    array: d.dimensions.as_ref().map(|_| element),
                    bounds,
                    public: d.visibility == ast::Visibility::Public,
                });
            }
            classes.push(Class {
                document: module.kind == ast::ModuleKind::Document,
                predeclared: module.kind == ast::ModuleKind::Document
                    || module.attributes.iter().any(|a| {
                        a.path
                            .first()
                            .is_some_and(|n| n.spelling.eq_ignore_ascii_case("VB_PredeclaredId"))
                            && matches!(a.value.kind, ast::ExprKind::Boolean(true))
                    }),
                module: mi,
                name: module_name(module),
                fields,
            });
        }
        for procedure in &module.procedures {
            if procedure.event
                && (module.kind == ast::ModuleKind::Standard
                    || procedure.visibility == ast::Visibility::Private
                    || procedure
                        .parameters
                        .iter()
                        .any(|p| p.optional || p.param_array))
            {
                return Err(err(
                    "Event requires a class/document and required parameters",
                    procedure.span,
                ));
            }
            kind(None, &procedure.name, references)?;
            if signatures.len() >= MAX_PROCEDURES {
                return Err(limit(procedure.span));
            }
            if !procedure_names.insert((
                mi,
                format!("{}:{:?}", procedure.name.key(), procedure.property),
            )) || declaration_names.contains(&procedure.name.key())
            {
                return Err(err(
                    "duplicate procedure/module symbol",
                    procedure.name.span,
                ));
            }
            if procedure.visibility == ast::Visibility::Friend {
                return Err(unsupported(
                    "Friend requires project static member dispatch",
                    procedure.span,
                ));
            }
            if procedure.property.is_some() && module.kind == ast::ModuleKind::Standard {
                return Err(unsupported(
                    "standard-module property execution",
                    procedure.span,
                ));
            }
            if matches!(
                procedure.property,
                Some(ast::PropertyKind::Let | ast::PropertyKind::Set)
            ) && procedure
                .parameters
                .last()
                .is_none_or(|p| p.optional || p.param_array)
            {
                return Err(err(
                    "property assignment requires a final required value parameter",
                    procedure.span,
                ));
            }
            let mut parameters = Vec::new();
            if procedure.parameters.len() > 256 {
                return Err(limit(procedure.span));
            }
            for (position, parameter) in procedure.parameters.iter().enumerate() {
                let element = kind(parameter.ty.as_ref(), &parameter.name, references)?;
                if parameter.param_array
                    && (!parameter.array
                        || element != ScalarKind::Variant
                        || parameter.optional
                        || parameter.default.is_some()
                        || position + 1 != procedure.parameters.len()
                        || parameter.by_val
                        || parameter.explicit_by_ref)
                {
                    return Err(err(
                        "ParamArray must be a final Variant array",
                        parameter.span,
                    ));
                }
                if parameter.array
                    && !parameter.param_array
                    && (parameter.by_val || parameter.optional)
                {
                    return Err(err(
                        "array parameters must be required ByRef",
                        parameter.span,
                    ));
                }
                let kind = if parameter.array {
                    ScalarKind::Variant
                } else {
                    element
                };
                let property_value = matches!(
                    procedure.property,
                    Some(ast::PropertyKind::Let | ast::PropertyKind::Set)
                ) && position + 1 == procedure.parameters.len();
                if !parameter.optional
                    && !property_value
                    && parameters.iter().any(|p: &BoundParameter| p.optional)
                {
                    return Err(err("required parameter after Optional", parameter.span));
                }
                let default = if parameter.optional {
                    let value = if let Some(value) = &parameter.default {
                        literal(value, references, Some(&constants))?
                    } else if kind == ScalarKind::Variant {
                        Value::Missing
                    } else {
                        return Err(err("typed Optional requires a default", parameter.span));
                    };
                    Some(
                        vba_runtime::bind(kind, &value)
                            .map_err(|_| err("invalid optional default", parameter.span))?,
                    )
                } else {
                    None
                };
                push(
                    &mut parameters,
                    BoundParameter {
                        nominal: nominal(parameter.ty.as_ref(), references)?,
                        name: parameter.name.spelling.clone(),
                        array: parameter.array.then_some(element),
                        param_array: parameter.param_array,
                        kind,
                        by_val: parameter.by_val || parameter.param_array || property_value,
                        optional: parameter.optional,
                        default,
                        span: parameter.span,
                    },
                    parameter.span,
                )?;
            }
            let result_kind = if procedure.kind == ast::ProcedureKind::Function {
                Some(kind(
                    procedure.result_type.as_ref(),
                    &procedure.name,
                    references,
                )?)
            } else {
                None
            };
            push(
                &mut signatures,
                Signature {
                    event: procedure.event,
                    property: procedure.property.clone(),
                    nominal_result: nominal(procedure.result_type.as_ref(), references)?,
                    module: mi,
                    name: procedure.name.spelling.clone(),
                    kind: procedure.kind,
                    visibility: procedure.visibility,
                    parameters,
                    result: result_kind,
                    span: procedure.span,
                },
                procedure.span,
            )?;
            push(&mut syntax, procedure, procedure.span)?;
        }
        push(&mut module_constants, constants, source_span)?;
        push(&mut modules, module.clone(), source_span)?;
    }
    // Matching property accessors share indexed parameter contracts and value identity.
    let mut property_groups = BTreeMap::<(usize, String), Vec<&Signature>>::new();
    for signature in signatures.iter().filter(|s| s.property.is_some()) {
        property_groups
            .entry((signature.module, signature.name.to_ascii_lowercase()))
            .or_default()
            .push(signature);
        if matches!(signature.property, Some(ast::PropertyKind::Set))
            && signature
                .parameters
                .last()
                .is_none_or(|value| !matches!(value.kind, ScalarKind::Object | ScalarKind::Variant))
        {
            return Err(err("Property Set requires an object value", signature.span));
        }
    }
    for group in property_groups.values() {
        let Some(getter) = group
            .iter()
            .find(|s| matches!(s.property, Some(ast::PropertyKind::Get)))
        else {
            continue;
        };
        for setter in group.iter().filter(|s| {
            matches!(
                s.property,
                Some(ast::PropertyKind::Let | ast::PropertyKind::Set)
            )
        }) {
            let Some((value, indices)) = setter.parameters.split_last() else {
                return Err(err("property value parameter missing", setter.span));
            };
            if getter.result != Some(value.kind)
                || getter.nominal_result != value.nominal
                || getter.parameters.len() != indices.len()
                || getter.parameters.iter().zip(indices).any(|(a, b)| {
                    !a.name.eq_ignore_ascii_case(&b.name)
                        || a.kind != b.kind
                        || a.nominal != b.nominal
                        || a.array != b.array
                        || a.by_val != b.by_val
                        || a.optional != b.optional
                        || a.param_array != b.param_array
                })
            {
                return Err(err(
                    "property accessor signatures or value types differ",
                    setter.span,
                ));
            }
            if matches!(setter.property, Some(ast::PropertyKind::Set))
                && !matches!(value.kind, ScalarKind::Object | ScalarKind::Variant)
            {
                return Err(err("Property Set requires an object value", setter.span));
            }
        }
    }
    let entries: Vec<_> = signatures
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            s.name.eq_ignore_ascii_case(entry)
                && parsed
                    .get(s.module)
                    .is_some_and(|p| p.module.kind == ast::ModuleKind::Standard)
        })
        .map(|(i, _)| i)
        .collect();
    if entries.len() != 1 {
        return Err(Diagnostic::new(
            "VBA0110",
            "entry procedure missing or ambiguous",
        ));
    }
    let entry = *entries
        .first()
        .ok_or_else(|| Diagnostic::new("VBA0110", "entry missing"))?;
    let entry_signature = signatures
        .get(entry)
        .ok_or_else(|| Diagnostic::new("VBA0110", "entry missing"))?;
    if entry_signature.parameters.iter().any(|p| !p.by_val) {
        return Err(err("entry parameters must be ByVal", entry_signature.span));
    }
    let mut lookup = Lookup {
        local: BTreeMap::new(),
        public: BTreeMap::new(),
    };
    for (id, sig) in signatures.iter().enumerate() {
        if sig.event {
            continue;
        }
        if !matches!(
            sig.property,
            Some(ast::PropertyKind::Let | ast::PropertyKind::Set)
        ) {
            lookup
                .local
                .insert((sig.module, sig.name.to_ascii_lowercase()), id);
        }
        if sig.visibility != ast::Visibility::Private
            && modules
                .get(sig.module)
                .is_some_and(|m| m.kind == ast::ModuleKind::Standard)
        {
            lookup
                .public
                .entry(sig.name.to_ascii_lowercase())
                .or_default()
                .push(id);
        }
    }
    if procedure_aliases.len() > 256 {
        return Err(Diagnostic::new("VBA0111", "procedure alias limit"));
    }
    let mut aliases = BTreeMap::new();
    let mut scope_names = BTreeSet::new();
    let mut standard_modules = BTreeMap::<String, Vec<usize>>::new();
    if !procedure_aliases.is_empty() {
        for (index, module) in modules.iter().enumerate() {
            let name = module_name(module).to_ascii_lowercase();
            budget.charge(512 + name.len(), module.source.span(0, 0)?)?;
            scope_names.insert(name.clone());
            if module.kind == ast::ModuleKind::Standard {
                standard_modules.entry(name).or_default().push(index);
            }
        }
    }
    for (alias, (owner, member)) in procedure_aliases {
        let valid = |name: &str| {
            !name.is_empty()
                && name.len() <= 128
                && name.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        };
        if alias.len() > 257
            || !(1..=2).contains(&alias.split('.').count())
            || !alias.split('.').all(valid)
            || !valid(owner)
            || !valid(member)
        {
            return Err(Diagnostic::new(
                "VBA0110",
                "invalid procedure alias identifier",
            ));
        }
        let owners = standard_modules
            .get(&owner.to_ascii_lowercase())
            .filter(|owners| owners.len() == 1)
            .ok_or_else(|| {
                Diagnostic::new("VBA0110", "procedure alias module is missing or ambiguous")
            })?;
        let module = *owners
            .first()
            .ok_or_else(|| Diagnostic::new("VBA0110", "procedure alias module missing"))?;
        let id = lookup
            .local
            .get(&(module, member.to_ascii_lowercase()))
            .copied()
            .filter(|id| {
                signatures.get(*id).is_some_and(|signature| {
                    signature.kind == ast::ProcedureKind::Function
                        && matches!(
                            signature.visibility,
                            ast::Visibility::Public | ast::Visibility::Default
                        )
                })
            })
            .ok_or_else(|| {
                Diagnostic::new(
                    "VBA0110",
                    "procedure alias requires a public standard Function",
                )
            })?;
        if aliases.insert(alias.to_ascii_lowercase(), id).is_some() {
            return Err(Diagnostic::new("VBA0110", "duplicate procedure alias"));
        }
        budget.charge(
            512 + alias.len() + owner.len() + member.len(),
            signatures
                .get(id)
                .ok_or_else(|| Diagnostic::new("VBA0110", "alias signature missing"))?
                .span,
        )?;
    }
    let mut procedures = Vec::new();
    for (sig, syntax) in signatures.iter().zip(syntax) {
        let module = modules
            .get(sig.module)
            .ok_or_else(|| err("module missing", sig.span))?;
        let explicit = module
            .options
            .iter()
            .any(|o| matches!(o, ast::ModuleOption::Explicit(_)));
        let inherited = module_constants
            .get(sig.module)
            .ok_or_else(|| err("module symbols missing", sig.span))?;
        for symbol in inherited.values() {
            if let Symbol::Constant(value) = symbol {
                budget.charge(256 + payload(value), sig.span)?;
            }
        }
        let mut binder = Binder {
            procedure_aliases: &aliases,
            scope_names: &scope_names,
            budget: &mut budget,
            lookup: &lookup,
            exported_constants: &exported_constants,
            signatures: &signatures,
            signature: sig,
            locals: Vec::new(),
            symbols: module_constants
                .get(sig.module)
                .cloned()
                .ok_or_else(|| err("module symbols missing", sig.span))?,
            explicit,
            base: module
                .options
                .iter()
                .find_map(|o| {
                    if let ast::ModuleOption::Base { value, .. } = o {
                        Some(*value)
                    } else {
                        None
                    }
                })
                .unwrap_or(0),
            imports,
            references,
            root_slots: BTreeMap::new(),
            loop_depth: 0,
            do_depth: 0,
            loop_controls: BTreeSet::new(),
            classes: &classes,
            with_stack: Vec::new(),
            me_slot: None,
            implicit_me: if module.kind == ast::ModuleKind::Document {
                document_members
                    .get(&module_name(module).to_ascii_lowercase())
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|name| name.to_ascii_lowercase())
                    .collect()
            } else {
                Vec::new()
            },
        };
        let mut local_names = BTreeSet::new();
        for param in &sig.parameters {
            binder.local(
                &param.name,
                param.kind,
                param.span,
                true,
                false,
                &mut local_names,
            )?;
            binder
                .locals
                .last_mut()
                .ok_or_else(|| err("parameter local", param.span))?
                .array = param.array;
            binder
                .locals
                .last_mut()
                .ok_or_else(|| err("parameter local", param.span))?
                .nominal = param.nominal.clone();
        }
        if let Some(kind) = sig.result {
            binder.local(
                &sig.name,
                kind,
                syntax.name.span,
                false,
                true,
                &mut local_names,
            )?;
            binder
                .locals
                .last_mut()
                .ok_or_else(|| err("result local", sig.span))?
                .nominal = sig.nominal_result.clone();
        }
        if module.kind != ast::ModuleKind::Standard {
            binder.local(
                "Me",
                ScalarKind::Object,
                syntax.name.span,
                false,
                false,
                &mut local_names,
            )?;
            binder
                .locals
                .last_mut()
                .ok_or_else(|| err("receiver local", sig.span))?
                .receiver = true;
            binder.me_slot = Some(binder.locals.len().saturating_sub(1));
        }
        binder.collect(&syntax.body, &mut local_names)?;
        // Host-generated procedures alias only the module variables they name.
        // The token set over-approximates the names a body can bind.
        let named = if generated_code
            .get(&module.source.id())
            .is_some_and(|start| syntax.span.start() >= *start)
        {
            let mut named = BTreeSet::new();
            let first = module
                .tokens
                .partition_point(|token| token.span.start() < syntax.span.start());
            for token in module
                .tokens
                .get(first..)
                .unwrap_or_default()
                .iter()
                .take_while(|token| token.span.end() <= syntax.span.end())
            {
                binder.budget.charge(1, token.span)?;
                if let Ok(text) = token.text(&module.source) {
                    named.insert(
                        text.trim_end_matches(['$', '%', '&', '!', '#', '@'])
                            .to_ascii_lowercase(),
                    );
                }
            }
            Some(named)
        } else {
            None
        };
        for declaration in &module.declarations {
            // Events declare signatures rather than executable bodies. Keep their
            // typed parameters; instance-field aliases belong to executable frames.
            if sig.event {
                continue;
            }
            if declaration.constant.is_some() || local_names.contains(&declaration.name.key()) {
                continue;
            }
            // Standard-module arrays are initialized through their alias below.
            if named
                .as_ref()
                .is_some_and(|named| !named.contains(&declaration.name.key()))
                && (module.kind != ast::ModuleKind::Standard || declaration.dimensions.is_none())
            {
                continue;
            }
            let element = kind(declaration.ty.as_ref(), &declaration.name, references)?;
            binder.local(
                &declaration.name.spelling,
                if declaration.dimensions.is_some() {
                    ScalarKind::Variant
                } else {
                    element
                },
                declaration.span,
                false,
                false,
                &mut local_names,
            )?;
            let local = binder
                .locals
                .last_mut()
                .ok_or_else(|| err("module local", declaration.span))?;
            if module.kind != ast::ModuleKind::Standard {
                local.field = Some(
                    u32::try_from(
                        module
                            .declarations
                            .iter()
                            .filter(|d| d.constant.is_none())
                            .position(|d| d.name.key() == declaration.name.key())
                            .ok_or_else(|| err("class field", declaration.span))?,
                    )
                    .map_err(|_| limit(declaration.span))?,
                );
            } else {
                local.persistent =
                    Some(format!("{}:module:{}", sig.module, declaration.name.key()));
            }
            local.auto_new = auto_new_type(declaration, references)?;
            local.array = declaration.dimensions.as_ref().map(|_| element);
            local.nominal = nominal(declaration.ty.as_ref(), references)?;
        }
        let mut body = binder.block(&syntax.body)?;
        let mut initializers = Vec::new();
        for declaration in &module.declarations {
            if let Some(dimensions) = &declaration.dimensions
                && module.kind == ast::ModuleKind::Standard
            {
                let slot = binder.slot(&declaration.name)?;
                let kind = binder
                    .locals
                    .get(slot)
                    .and_then(|l| l.array)
                    .ok_or_else(|| err("module array shadowed", declaration.span))?;
                let dimensions = binder.constant_bounds(dimensions)?;
                let site = syntax.body.first().map(|s| s.site).unwrap_or(syntax.end);
                push(
                    &mut initializers,
                    Statement {
                        site,
                        kind: StatementKind::ArrayInit {
                            slot,
                            kind,
                            dynamic: dimensions.is_empty(),
                            dimensions,
                        },
                    },
                    site.span,
                )?;
            }
        }
        initializers.append(&mut body);
        let body = initializers;
        push(
            &mut procedures,
            BoundProcedure {
                signature: sig.clone(),
                locals: binder.locals,
                body,
                end: syntax.end,
            },
            sig.span,
        )?;
    }
    Ok(BoundProgram {
        classes,
        modules,
        procedures,
        entry,
    })
}
#[derive(Clone, Debug)]
enum Symbol {
    Local(usize),
    Constant(Value),
}
struct Lookup {
    local: BTreeMap<(usize, String), usize>,
    public: BTreeMap<String, Vec<usize>>,
}
struct Binder<'a> {
    procedure_aliases: &'a BTreeMap<String, usize>,
    scope_names: &'a BTreeSet<String>,
    classes: &'a [Class],
    budget: &'a mut Budget,
    lookup: &'a Lookup,
    exported_constants: &'a BTreeMap<String, Vec<(usize, Value)>>,
    signatures: &'a [Signature],
    signature: &'a Signature,
    locals: Vec<BoundLocal>,
    symbols: BTreeMap<String, Symbol>,
    explicit: bool,
    base: u8,
    imports: &'a [vba_foreign::Import],
    references: &'a vba_foreign::ReferenceSet,
    root_slots: BTreeMap<String, usize>,
    loop_depth: usize,
    /// Nesting depth of `Do` loops, tracked separately from `loop_depth` so
    /// `Exit Do` is only accepted inside a `Do` body.
    do_depth: usize,
    loop_controls: BTreeSet<usize>,
    /// Innermost-first stack of hidden `With` receiver slots.
    with_stack: Vec<usize>,
    /// The instance receiver (`Me`) slot in class/document modules.
    me_slot: Option<usize>,
    /// Host-declared implicit `Me` member names for document modules.
    implicit_me: Vec<String>,
}
impl Binder<'_> {
    fn procedure_alias(&self, expr: &ast::Expr) -> Option<usize> {
        if self.procedure_aliases.is_empty() {
            return None;
        }
        let path = reference_path(expr)?;
        let root = path.split('.').next()?.to_ascii_lowercase();
        if self.symbols.contains_key(&root)
            || self
                .lookup
                .local
                .contains_key(&(self.signature.module, root.clone()))
            || self.lookup.public.contains_key(&root)
            || self.scope_names.contains(&root)
            || self
                .imports
                .iter()
                .any(|import| import.name.eq_ignore_ascii_case(&root))
        {
            return None;
        }
        self.procedure_aliases
            .get(&path.to_ascii_lowercase())
            .copied()
    }
    fn local(
        &mut self,
        name: &str,
        kind: ScalarKind,
        span: Span,
        parameter: bool,
        result: bool,
        names: &mut BTreeSet<String>,
    ) -> Result<()> {
        if self.locals.len() >= MAX_SLOTS {
            return Err(limit(span));
        }
        if !names.insert(name.to_ascii_lowercase()) {
            return Err(err("duplicate local/parameter/result", span));
        }
        let index = self.locals.len();
        self.symbols
            .insert(name.to_ascii_lowercase(), Symbol::Local(index));
        push(
            &mut self.locals,
            BoundLocal {
                auto_new: None,
                field: None,
                receiver: false,
                nominal: None,
                host_root: false,
                persistent: None,
                array: None,
                name: name.into(),
                kind,
                span,
                parameter,
                result,
                synthetic: false,
            },
            span,
        )
    }
    fn collect(&mut self, body: &[ast::Statement], names: &mut BTreeSet<String>) -> Result<()> {
        for statement in body {
            match &statement.kind {
                ast::StatementKind::Declare(declarations) => {
                    for d in declarations {
                        if d.with_events {
                            return Err(err("WithEvents is module-level only", d.span));
                        }
                        if let Some(expr) = &d.constant {
                            if nominal(d.ty.as_ref(), self.references)?.is_some() {
                                return Err(err("object constant declaration is invalid", d.span));
                            }
                            kind(None, &d.name, self.references)?;

                            if !names.insert(d.name.key()) {
                                return Err(err("duplicate local constant", d.span));
                            }
                            let value = literal(expr, self.references, Some(&self.symbols))?;
                            let value = if d.ty.is_some() {
                                vba_runtime::bind(
                                    kind(d.ty.as_ref(), &d.name, self.references)?,
                                    &value,
                                )
                                .map_err(|_| err("invalid typed constant", d.span))?
                            } else {
                                value
                            };
                            self.symbols.insert(d.name.key(), Symbol::Constant(value));
                        } else {
                            let element = kind(d.ty.as_ref(), &d.name, self.references)?;
                            self.local(
                                &d.name.spelling,
                                if d.dimensions.is_some() {
                                    ScalarKind::Variant
                                } else {
                                    element
                                },
                                d.span,
                                false,
                                false,
                                names,
                            )?;
                            let local = self
                                .locals
                                .last_mut()
                                .ok_or_else(|| err("declaration local", d.span))?;
                            local.auto_new = auto_new_type(d, self.references)?;
                            local.array = d.dimensions.as_ref().map(|_| element);
                            local.nominal = nominal(d.ty.as_ref(), self.references)?;
                            if d.persistent {
                                local.persistent = Some(format!(
                                    "{}:{}:{}",
                                    self.signature.module,
                                    self.signature.name.to_ascii_lowercase(),
                                    d.name.key()
                                ));
                            }
                        }
                    }
                }
                ast::StatementKind::If {
                    arms, otherwise, ..
                } => {
                    for arm in arms {
                        self.collect(&arm.body, names)?;
                    }
                    self.collect(otherwise, names)?;
                }
                ast::StatementKind::With { body, .. } => self.collect(body, names)?,
                ast::StatementKind::For(loop_) => self.collect(&loop_.body, names)?,
                ast::StatementKind::ForEach(loop_) => self.collect(&loop_.body, names)?,
                _ => (),
            }
        }
        Ok(())
    }
    /// Allocate the hidden object slot holding one `With` receiver.
    fn with_receiver_slot(&mut self, span: Span) -> Result<usize> {
        if self.with_stack.len() >= 32 {
            return Err(limit(span));
        }
        if self.locals.len() >= MAX_SLOTS {
            return Err(limit(span));
        }
        let index = self.locals.len();
        push(
            &mut self.locals,
            BoundLocal {
                auto_new: None,
                field: None,
                receiver: false,
                nominal: None,
                host_root: false,
                persistent: None,
                array: None,
                // Opaque metadata name; bracketed forms are never VBA identifiers,
                // and the compiler keeps the slot invisible to debugger locals.
                name: format!("<with{index}>"),
                kind: ScalarKind::Object,
                span,
                parameter: false,
                result: false,
                synthetic: true,
            },
            span,
        )?;
        Ok(index)
    }
    /// Bind a member dispatch against the instance receiver (`Me`) for the
    /// document-module implicit-member rule. Bare names declared by the host as
    /// eligible members resolve here before host globals.
    fn me_member(&mut self, member: &str, arguments: &[ast::Argument], span: Span) -> Result<Expr> {
        let slot = self.me_slot.ok_or_else(|| err("receiver local", span))?;
        let target = Expr {
            span,
            kind: ExprKind::Local(slot),
        };
        let mut args = Vec::new();
        let mut named = false;
        for arg in arguments {
            if arg.name.is_some() {
                named = true;
            } else if named {
                return Err(err("positional argument after named", arg.span));
            }
            push(
                &mut args,
                ForeignArgument {
                    reference: false,
                    name: arg.name.as_ref().map(|n| n.spelling.clone()),
                    value: arg.value.as_ref().map(|e| self.expr(e)).transpose()?,
                },
                arg.span,
            )?;
        }
        Ok(Expr {
            span,
            kind: ExprKind::Foreign {
                target: Box::new(target),
                kind: if arguments.is_empty() {
                    ForeignKind::Get
                } else {
                    ForeignKind::Call
                },
                member: member.to_string(),
                arguments: args,
            },
        })
    }
    /// Document-module implicit-member rule: the bare name is an eligible `Me`
    /// member not shadowed by a local or a project declaration.
    fn implicit_me_member(&self, name: &ast::Name) -> bool {
        !self.symbols.contains_key(&name.key())
            && !self
                .lookup
                .local
                .contains_key(&(self.signature.module, name.key()))
            && !self.lookup.public.contains_key(&name.key())
            && !self.exported_constants.contains_key(&name.key())
            && self.implicit_me.iter().any(|member| *member == name.key())
    }
    fn symbol(&mut self, name: &ast::Name) -> Result<Symbol> {
        if let Some(symbol) = self.symbols.get(&name.key()) {
            self.budget.charge(
                256 + match symbol {
                    Symbol::Constant(v) => payload(v),
                    _ => 0,
                },
                name.span,
            )?;
            return Ok(symbol.clone());
        }
        if self
            .imports
            .iter()
            .any(|i| i.name.eq_ignore_ascii_case(&name.spelling))
        {
            return Err(err(
                "host import is not writable; declare a local to shadow it",
                name.span,
            ));
        }
        if self.procedure_aliases.contains_key(&name.key()) {
            return Err(err(
                "library function is not writable; declare a local to shadow it",
                name.span,
            ));
        }
        if let Some(value) = self.exported_constant(name)? {
            self.budget.charge(256 + payload(&value), name.span)?;
            return Ok(Symbol::Constant(value));
        }
        if let Some(value) = self
            .references
            .constant(&name.spelling)
            .map_err(|d| d.at(name.span))?
        {
            self.budget.charge(256 + payload(value), name.span)?;
            return Ok(Symbol::Constant(value.clone()));
        }
        if let Some(value) = intrinsic_constant(&name.key()) {
            self.budget.charge(256, name.span)?;
            return Ok(Symbol::Constant(value));
        }
        if self.explicit {
            return Err(err(format!("undeclared name {}", name.spelling), name.span));
        }
        if self
            .lookup
            .local
            .contains_key(&(self.signature.module, name.key()))
            || self.lookup.public.contains_key(&name.key())
        {
            return Err(err("procedure used as writable local", name.span));
        }
        if self.locals.len() >= MAX_SLOTS {
            return Err(limit(name.span));
        }
        kind(None, name, self.references)?;
        let index = self.locals.len();
        push(
            &mut self.locals,
            BoundLocal {
                auto_new: None,
                field: None,
                receiver: false,
                nominal: None,
                host_root: false,
                persistent: None,
                array: None,
                name: name.spelling.clone(),
                kind: ScalarKind::Variant,
                span: name.span,
                parameter: false,
                result: false,
                synthetic: false,
            },
            name.span,
        )?;
        let symbol = Symbol::Local(index);
        self.symbols.insert(name.key(), symbol.clone());
        Ok(symbol)
    }
    fn slot(&mut self, name: &ast::Name) -> Result<usize> {
        match self.symbol(name)? {
            Symbol::Local(slot) => Ok(slot),
            Symbol::Constant(_) => Err(err("constant is not writable", name.span)),
        }
    }
    /// A `Public Const` of another standard module, after locals, the
    /// module's own constants and its own procedures. Two such constants, or
    /// one and another module's public procedure, make the name ambiguous.
    fn exported_constant(&self, name: &ast::Name) -> Result<Option<Value>> {
        if self.symbols.contains_key(&name.key())
            || self
                .lookup
                .local
                .contains_key(&(self.signature.module, name.key()))
        {
            return Ok(None);
        }
        let Some(found) = self.exported_constants.get(&name.key()) else {
            return Ok(None);
        };
        let mut others = found
            .iter()
            .filter(|(module, _)| *module != self.signature.module);
        let Some((_, value)) = others.next() else {
            return Ok(None);
        };
        if others.next().is_some() || self.lookup.public.contains_key(&name.key()) {
            return Err(err(format!("ambiguous name {}", name.spelling), name.span));
        }
        Ok(Some(value.clone()))
    }
    fn callee(&self, name: &ast::Name) -> Result<usize> {
        let is_result = self.signature.kind == ast::ProcedureKind::Function
            && name.spelling.eq_ignore_ascii_case(&self.signature.name);
        if self.symbols.contains_key(&name.key()) && !is_result {
            return Err(unsupported(
                "local application/array/default member",
                name.span,
            ));
        }
        if let Some(id) = self.lookup.local.get(&(self.signature.module, name.key())) {
            return Ok(*id);
        }
        if self.exported_constant(name)?.is_some() {
            return Err(err(
                format!("constant {} is not a procedure", name.spelling),
                name.span,
            ));
        }
        let ids = self.lookup.public.get(&name.key()).ok_or_else(|| {
            if matches!(
                name.key().as_str(),
                "cverr"
                    | "ismissing"
                    | "cint"
                    | "clng"
                    | "cdbl"
                    | "cstr"
                    | "cbool"
                    | "cdate"
                    | "ccur"
                    | "cbyte"
                    | "csng"
                    | "clnglng"
                    | "len"
                    | "abs"
                    | "round"
            ) {
                unsupported("intrinsic function binding", name.span)
            } else {
                err(format!("unknown procedure {}", name.spelling), name.span)
            }
        })?;
        if ids.len() != 1 {
            return Err(err("ambiguous procedure", name.span));
        }
        ids.first()
            .copied()
            .ok_or_else(|| err("unknown procedure", name.span))
    }
    fn arguments(
        &mut self,
        id: usize,
        args: &[ast::Argument],
        span: Span,
    ) -> Result<Vec<Argument>> {
        let sig = self
            .signatures
            .get(id)
            .ok_or_else(|| err("callee missing", span))?;
        if args.len() > sig.parameters.len()
            && !sig.parameters.last().is_some_and(|p| p.param_array)
        {
            return Err(err("argument count mismatch", span));
        }
        let params = sig.parameters.clone();
        let mut used = BTreeSet::new();
        let mut named = false;
        let mut result = Vec::new();
        for (position, arg) in args.iter().enumerate() {
            if params.last().is_some_and(|p| p.param_array)
                && position >= params.len().saturating_sub(1)
                && arg.name.is_none()
                && !named
            {
                let index = params
                    .len()
                    .checked_sub(1)
                    .ok_or_else(|| err("ParamArray signature", span))?;
                let mut values = Vec::new();
                for arg in args.iter().skip(position) {
                    if arg.name.is_some() || arg.value.is_none() {
                        return Err(err(
                            "ParamArray requires present positional values",
                            arg.span,
                        ));
                    }
                    let value = arg
                        .value
                        .as_ref()
                        .ok_or_else(|| err("ParamArray value", arg.span))?;
                    push(&mut values, self.value_expr(value)?, arg.span)?;
                }
                used.insert(index);
                push(
                    &mut result,
                    Argument::Mapped {
                        parameter: index,
                        argument: Box::new(Argument::Value(Expr {
                            span,
                            kind: ExprKind::Intrinsic {
                                function: vba_values::Intrinsic::Array,
                                arguments: values,
                                plan: None,
                            },
                        })),
                    },
                    span,
                )?;
                break;
            }
            let index = if let Some(name) = &arg.name {
                named = true;
                params
                    .iter()
                    .position(|p| p.name.eq_ignore_ascii_case(&name.spelling))
                    .ok_or_else(|| err("unknown named argument", name.span))?
            } else {
                if named {
                    return Err(err("positional argument after named", arg.span));
                }
                position
            };
            if !used.insert(index) {
                return Err(err("duplicate argument", arg.span));
            }
            let param = params
                .get(index)
                .ok_or_else(|| err("argument count mismatch", span))?;
            if param.param_array {
                return Err(err("ParamArray cannot be named", arg.span));
            }
            let bound = if let Some(expr) = &arg.value {
                if param.by_val {
                    Argument::Value(
                        if param.array.is_none()
                            && !matches!(param.kind, ScalarKind::Object | ScalarKind::Variant)
                        {
                            self.value_expr(expr)?
                        } else {
                            self.expr(expr)?
                        },
                    )
                } else if let ast::ExprKind::Name(name) = &expr.kind {
                    let slot = self.slot(name)?;
                    if self.locals.get(slot).is_none_or(|l| {
                        l.kind != param.kind
                            || l.nominal != param.nominal
                            || (param.array.is_some() && l.array != param.array)
                    }) {
                        return Err(err("ByRef declared type mismatch", expr.span));
                    }
                    Argument::Reference(slot)
                } else {
                    let bound = self.expr(expr)?;
                    if let Some(field) = self.project_field(&bound)
                        && !matches!(expr.kind, ast::ExprKind::Parenthesized(_))
                    {
                        if field.kind != param.kind
                            || field.nominal != param.nominal
                            || field.array != param.array
                        {
                            return Err(err("ByRef project field type mismatch", expr.span));
                        }
                        push(
                            &mut result,
                            Argument::Mapped {
                                parameter: index,
                                argument: Box::new(Argument::DefaultReference {
                                    value: bound,
                                    kind: param.kind,
                                    nominal: param.nominal.clone(),
                                }),
                            },
                            arg.span,
                        )?;
                        continue;
                    }
                    if matches!(&bound.kind,ExprKind::Foreign{kind:ForeignKind::DefaultGet,target,..} if matches!(target.kind,ExprKind::Local(_)))
                        && matches!(expr.kind, ast::ExprKind::Apply { .. })
                    {
                        Argument::DefaultReference {
                            value: bound,
                            kind: param.kind,
                            nominal: param.nominal.clone(),
                        }
                    } else if let ExprKind::Element {
                        slot,
                        indices,
                        kind,
                    } = bound.kind
                    {
                        if kind != param.kind
                            || self.locals.get(slot).and_then(|l| l.nominal.as_ref())
                                != param.nominal.as_ref()
                        {
                            return Err(err("ByRef array element type mismatch", expr.span));
                        }
                        Argument::Element {
                            slot,
                            indices,
                            kind,
                        }
                    } else {
                        Argument::Temporary {
                            nominal: param.nominal.clone(),
                            value: if matches!(param.kind, ScalarKind::Object | ScalarKind::Variant)
                            {
                                bound
                            } else {
                                self.value_context(bound)
                            },
                            kind: param.kind,
                        }
                    }
                }
            } else {
                let value = param
                    .default
                    .as_ref()
                    .ok_or_else(|| err("missing required argument", arg.span))?;
                let expr = Expr {
                    span: arg.span,
                    kind: ExprKind::Constant(value.clone()),
                };
                if param.by_val {
                    Argument::Value(expr)
                } else {
                    Argument::Temporary {
                        nominal: param.nominal.clone(),
                        value: expr,
                        kind: param.kind,
                    }
                }
            };
            push(
                &mut result,
                Argument::Mapped {
                    parameter: index,
                    argument: Box::new(bound),
                },
                arg.span,
            )?;
        }
        for (index, param) in params.iter().enumerate() {
            if used.contains(&index) {
                continue;
            }
            if param.param_array {
                push(
                    &mut result,
                    Argument::Mapped {
                        parameter: index,
                        argument: Box::new(Argument::Value(Expr {
                            span,
                            kind: ExprKind::Intrinsic {
                                function: vba_values::Intrinsic::Array,
                                arguments: Vec::new(),
                                plan: None,
                            },
                        })),
                    },
                    span,
                )?;
                continue;
            }
            let value = param
                .default
                .as_ref()
                .ok_or_else(|| err("missing required argument", span))?;
            let expr = Expr {
                span,
                kind: ExprKind::Constant(value.clone()),
            };
            let bound = if param.by_val {
                Argument::Value(expr)
            } else {
                Argument::Temporary {
                    nominal: param.nominal.clone(),
                    value: expr,
                    kind: param.kind,
                }
            };
            push(
                &mut result,
                Argument::Mapped {
                    parameter: index,
                    argument: Box::new(bound),
                },
                span,
            )?;
        }
        if args.len() == params.len() && args.iter().all(|a| a.name.is_none() && a.value.is_some())
        {
            result = result
                .into_iter()
                .map(|a| {
                    if let Argument::Mapped { argument, .. } = a {
                        *argument
                    } else {
                        a
                    }
                })
                .collect();
        }
        Ok(result)
    }
    fn expression_nominal(&self, expr: &Expr) -> Option<vba_values::NominalType> {
        match &expr.kind {
            ExprKind::Local(slot) => {
                let local = self.locals.get(*slot)?;
                local.nominal.clone().or_else(|| {
                    if local.receiver {
                        self.classes
                            .iter()
                            .find(|c| c.module == self.signature.module)
                            .and_then(|c| {
                                vba_values::NominalType::new("VBAProject", "1", &c.name).ok()
                            })
                    } else {
                        None
                    }
                })
            }
            ExprKind::New(module) | ExprKind::DefaultInstance(module) => self
                .classes
                .iter()
                .find(|c| c.module == *module)
                .and_then(|c| vba_values::NominalType::new("VBAProject", "1", &c.name).ok()),
            ExprKind::Call { procedure, .. } => {
                self.signatures.get(*procedure)?.nominal_result.clone()
            }
            ExprKind::Foreign { target, member, .. } => {
                let ty = self.expression_nominal(target)?;
                let class = self.classes.iter().find(|c| {
                    ty.library().eq_ignore_ascii_case("VBAProject")
                        && c.name.eq_ignore_ascii_case(ty.name())
                })?;
                class
                    .fields
                    .iter()
                    .find(|f| f.name.eq_ignore_ascii_case(member))
                    .and_then(|f| f.nominal.clone())
                    .or_else(|| {
                        self.signatures
                            .iter()
                            .find(|s| {
                                s.module == class.module
                                    && s.name.eq_ignore_ascii_case(member)
                                    && !matches!(
                                        s.property,
                                        Some(ast::PropertyKind::Let | ast::PropertyKind::Set)
                                    )
                            })
                            .and_then(|s| s.nominal_result.clone())
                    })
            }
            _ => None,
        }
    }
    fn project_field(&self, expr: &Expr) -> Option<&ClassField> {
        let ExprKind::Foreign {
            target,
            member,
            kind: ForeignKind::Get,
            arguments,
        } = &expr.kind
        else {
            return None;
        };
        if !arguments.is_empty() {
            return None;
        }
        let ty = self.expression_nominal(target)?;
        self.classes
            .iter()
            .find(|c| {
                ty.library().eq_ignore_ascii_case("VBAProject")
                    && c.name.eq_ignore_ascii_case(ty.name())
            })?
            .fields
            .iter()
            .find(|f| f.name.eq_ignore_ascii_case(member))
    }
    fn check_project_member(
        &mut self,
        target: &Expr,
        member: &ast::Name,
        args: &[ast::Argument],
        kind: ForeignKind,
        extra: Option<&ast::Expr>,
    ) -> Result<()> {
        let Some(ty) = self.expression_nominal(target) else {
            return Ok(());
        };
        let Some(class) = self.classes.iter().find(|c| {
            ty.library().eq_ignore_ascii_case("VBAProject")
                && c.name.eq_ignore_ascii_case(ty.name())
        }) else {
            return Ok(());
        };
        if class.document
            && !class
                .fields
                .iter()
                .any(|field| field.name.eq_ignore_ascii_case(&member.spelling))
            && !self.signatures.iter().any(|signature| {
                signature.module == class.module
                    && signature.name.eq_ignore_ascii_case(&member.spelling)
            })
        {
            // Unknown members on a document-module receiver are late-bound by the host object
            // bound to that document code name. The VM still enforces local class members below.
            return Ok(());
        }
        let inside = class.module == self.signature.module;
        if let Some(field) = class
            .fields
            .iter()
            .find(|f| f.name.eq_ignore_ascii_case(&member.spelling))
        {
            if !field.public && !inside {
                return Err(err("private project field is inaccessible", member.span));
            }
            if !args.is_empty() {
                return Err(err("project field takes no index arguments", member.span));
            }
            if matches!(kind, ForeignKind::Set)
                && !matches!(field.kind, ScalarKind::Object | ScalarKind::Variant)
            {
                return Err(err("Set requires an object field", member.span));
            }
            return Ok(());
        }
        let id = self
            .signatures
            .iter()
            .position(|s| {
                s.module == class.module
                    && !s.event
                    && s.name.eq_ignore_ascii_case(&member.spelling)
                    && matches!(
                        (&s.property, kind),
                        (
                            Some(ast::PropertyKind::Get),
                            ForeignKind::Get | ForeignKind::Call
                        ) | (None, ForeignKind::Call | ForeignKind::Get)
                            | (Some(ast::PropertyKind::Let), ForeignKind::Let)
                            | (Some(ast::PropertyKind::Set), ForeignKind::Set)
                    )
            })
            .ok_or_else(|| {
                err(
                    "unknown project member or invalid property access",
                    member.span,
                )
            })?;
        let sig = self
            .signatures
            .get(id)
            .ok_or_else(|| err("project member signature", member.span))?;
        if sig.visibility == ast::Visibility::Private && !inside {
            return Err(err("private project member is inaccessible", member.span));
        }
        let mut used = BTreeSet::new();
        let params = sig.parameters.clone();
        for (position, argument) in args.iter().enumerate() {
            let index = if let Some(name) = &argument.name {
                params
                    .iter()
                    .position(|p| p.name.eq_ignore_ascii_case(&name.spelling))
                    .ok_or_else(|| err("unknown named project argument", name.span))?
            } else {
                position
            };
            if !used.insert(index) {
                return Err(err("duplicate project argument", argument.span));
            }
            let param = params
                .get(index)
                .ok_or_else(|| err("project argument count mismatch", argument.span))?;
            if argument.value.is_none() && !param.optional {
                return Err(err("missing required project argument", argument.span));
            }
            if !param.by_val
                && let Some(value) = &argument.value
            {
                let bound = self.expr(value)?;
                let declaration = if let ExprKind::Local(slot) = &bound.kind {
                    self.locals
                        .get(*slot)
                        .map(|l| (l.kind, l.nominal.clone(), l.array))
                } else {
                    self.project_field(&bound)
                        .map(|f| (f.kind, f.nominal.clone(), f.array))
                };
                if let Some((kind, nominal, array)) = declaration
                    && (kind != param.kind
                        || nominal != param.nominal
                        || param.array.is_some() && array != param.array)
                {
                    return Err(err("ByRef project argument type mismatch", value.span));
                }
            }
        }
        if extra.is_some() {
            let index = params
                .len()
                .checked_sub(1)
                .ok_or_else(|| err("property value parameter missing", member.span))?;
            if !used.insert(index) {
                return Err(err("duplicate property value argument", member.span));
            }
        }
        if params
            .iter()
            .enumerate()
            .any(|(i, p)| !p.optional && !p.param_array && !used.contains(&i))
        {
            return Err(err("missing required project argument", member.span));
        }
        Ok(())
    }
    fn foreign(
        &mut self,
        target: &ast::Expr,
        member: &ast::Name,
        arguments: &[ast::Argument],
        kind: ForeignKind,
        extra: Option<&ast::Expr>,
    ) -> Result<Expr> {
        if let Some(mut path) = reference_path(target)
            && let Some(root) = path.split('.').next()
            && !self.symbols.contains_key(&root.to_ascii_lowercase())
            && !self
                .lookup
                .local
                .contains_key(&(self.signature.module, root.to_ascii_lowercase()))
            && !self.lookup.public.contains_key(&root.to_ascii_lowercase())
            && !self
                .imports
                .iter()
                .any(|i| i.name.eq_ignore_ascii_case(root))
        {
            path.push('.');
            path.push_str(&member.spelling);
            if self
                .references
                .constant(&path)
                .map_err(|d| d.at(member.span))?
                .is_some()
            {
                return Err(err("constant is not writable or callable", member.span));
            }
        }
        // Method aliases own the whole application. Getter aliases first resolve
        // their value, then retain the requested member/kind/arguments.
        let mut implicit_receiver: Option<Expr> = None;
        if let ast::ExprKind::Name(name) = &target.kind
            && !self.symbols.contains_key(&name.key())
        {
            if self.implicit_me_member(name) {
                // The implicit member is the RECEIVER of the requested member:
                // `Content.Text = x` in ThisDocument is `Me.Content.Text = x`.
                implicit_receiver = Some(self.me_member(&name.spelling, &[], target.span)?);
            } else if let Some(import) = self
                .imports
                .iter()
                .find(|i| i.name.eq_ignore_ascii_case(&name.spelling))
                .filter(|i| i.member.is_some() && i.kind == vba_foreign::InvokeKind::Call)
                .cloned()
            {
                if !matches!(kind, ForeignKind::Call | ForeignKind::Get) {
                    return Err(unsupported("import member write", member.span));
                }
                return self.imported(&import, arguments, target.span);
            }
        }
        let bound_target = match implicit_receiver {
            Some(receiver) => receiver,
            None => self.expr(target)?,
        };
        self.check_project_member(&bound_target, member, arguments, kind, extra)?;
        if let ExprKind::Local(slot) = &bound_target.kind
            && self
                .locals
                .get(*slot)
                .is_some_and(|l| !matches!(l.kind, ScalarKind::Object | ScalarKind::Variant))
        {
            return Err(unsupported("foreign target must be an Object", target.span));
        }
        let mut args = Vec::new();
        let mut named = false;
        for arg in arguments {
            if arg.name.is_some() {
                named = true;
            } else if named {
                return Err(err("positional argument after named", arg.span));
            }
            push(
                &mut args,
                ForeignArgument {
                    reference: !self.classes.is_empty()
                        && (matches!(
                            arg.value.as_ref().map(|e| &e.kind),
                            Some(ast::ExprKind::Name(_))
                        ) || arg
                            .value
                            .as_ref()
                            .map(|e| self.expr(e))
                            .transpose()?
                            .as_ref()
                            .is_some_and(|e| {
                                self.project_field(e).is_some()
                                    || matches!(e.kind, ExprKind::Element { .. })
                            })),
                    name: arg.name.as_ref().map(|n| n.spelling.clone()),
                    value: arg.value.as_ref().map(|e| self.expr(e)).transpose()?,
                },
                arg.span,
            )?;
        }
        if let Some(value) = extra {
            push(
                &mut args,
                ForeignArgument {
                    reference: false,
                    name: Some("$value".into()),
                    value: Some(if matches!(kind, ForeignKind::Set) {
                        self.expr(value)?
                    } else {
                        self.value_expr(value)?
                    }),
                },
                value.span,
            )?;
        }
        Ok(Expr {
            span: member.span,
            kind: ExprKind::Foreign {
                target: Box::new(bound_target),
                kind,
                member: member.spelling.clone(),
                arguments: args,
            },
        })
    }
    fn default_member(
        &mut self,
        target: &ast::Expr,
        arguments: &[ast::Argument],
        kind: ForeignKind,
        extra: Option<&ast::Expr>,
    ) -> Result<Expr> {
        let bound_target = self.expr(target)?;
        let mut args = Vec::new();
        let mut names = BTreeSet::new();
        for arg in arguments {
            if let Some(name) = &arg.name {
                if !names.insert(name.key()) {
                    return Err(err("duplicate named argument", arg.span));
                }
            } else if !names.is_empty() {
                return Err(err("positional argument after named", arg.span));
            }
            push(
                &mut args,
                ForeignArgument {
                    reference: matches!(
                        arg.value.as_ref().map(|e| &e.kind),
                        Some(ast::ExprKind::Name(_))
                    ),
                    name: arg.name.as_ref().map(|n| n.spelling.clone()),
                    value: arg.value.as_ref().map(|e| self.expr(e)).transpose()?,
                },
                arg.span,
            )?;
        }
        if let Some(value) = extra {
            // The assignment operand is not a positional source argument.
            push(
                &mut args,
                ForeignArgument {
                    reference: false,
                    name: Some("$value".into()),
                    value: Some(if matches!(kind, ForeignKind::DefaultSet) {
                        self.expr(value)?
                    } else {
                        self.value_expr(value)?
                    }),
                },
                value.span,
            )?;
        }
        Ok(Expr {
            span: target.span,
            kind: ExprKind::Foreign {
                target: Box::new(bound_target),
                kind,
                member: String::new(),
                arguments: args,
            },
        })
    }
    fn value_expr(&mut self, source: &ast::Expr) -> Result<Expr> {
        let value = self.expr(source)?;
        Ok(self.value_context(value))
    }
    fn value_context(&self, value: Expr) -> Expr {
        let needed = match &value.kind {
            ExprKind::Local(slot) => self.locals.get(*slot).is_some_and(|l| {
                l.array.is_none() && matches!(l.kind, ScalarKind::Object | ScalarKind::Variant)
            }),
            ExprKind::Foreign { .. }
            | ExprKind::Element { .. }
            | ExprKind::DefaultInstance(_)
            | ExprKind::New(_) => true,
            ExprKind::Call { procedure, .. } => self.signatures.get(*procedure).is_some_and(|s| {
                matches!(s.result, Some(ScalarKind::Object | ScalarKind::Variant))
            }),
            _ => false,
        };
        if needed {
            Expr {
                span: value.span,
                kind: ExprKind::Foreign {
                    target: Box::new(value),
                    kind: ForeignKind::ValueGet,
                    member: String::new(),
                    arguments: vec![],
                },
            }
        } else {
            value
        }
    }
    fn imported(
        &mut self,
        import: &vba_foreign::Import,
        args: &[ast::Argument],
        span: Span,
    ) -> Result<Expr> {
        let slot = if let Some(slot) = self.root_slots.get(&import.root.to_ascii_lowercase()) {
            *slot
        } else {
            if self.locals.len() >= MAX_SLOTS {
                return Err(limit(span));
            }
            let slot = self.locals.len();
            push(
                &mut self.locals,
                BoundLocal {
                    auto_new: None,
                    field: None,
                    receiver: false,
                    nominal: None,
                    host_root: true,
                    persistent: None,
                    array: None,
                    name: import.root.clone(),
                    kind: ScalarKind::Object,
                    span,
                    parameter: false,
                    result: false,
                    synthetic: false,
                },
                span,
            )?;
            self.root_slots
                .insert(import.root.to_ascii_lowercase(), slot);
            slot
        };
        let target = Expr {
            span,
            kind: ExprKind::Local(slot),
        };
        let Some(member) = &import.member else {
            if args.is_empty() {
                return Ok(target);
            }
            let mut arguments = Vec::new();
            for arg in args {
                push(
                    &mut arguments,
                    ForeignArgument {
                        reference: matches!(
                            arg.value.as_ref().map(|e| &e.kind),
                            Some(ast::ExprKind::Name(_))
                        ),
                        name: arg.name.as_ref().map(|n| n.spelling.clone()),
                        value: arg.value.as_ref().map(|e| self.expr(e)).transpose()?,
                    },
                    arg.span,
                )?;
            }
            return Ok(Expr {
                span,
                kind: ExprKind::Foreign {
                    target: Box::new(target),
                    kind: ForeignKind::DefaultGet,
                    member: String::new(),
                    arguments,
                },
            });
        };
        let mut arguments = Vec::new();
        let mut named = false;
        for arg in args {
            if arg.name.is_some() {
                named = true;
            } else if named {
                return Err(err("positional after named host argument", arg.span));
            }
            push(
                &mut arguments,
                ForeignArgument {
                    reference: !self.classes.is_empty()
                        && matches!(
                            arg.value.as_ref().map(|e| &e.kind),
                            Some(ast::ExprKind::Name(_))
                        ),
                    name: arg.name.as_ref().map(|n| n.spelling.clone()),
                    value: arg.value.as_ref().map(|e| self.expr(e)).transpose()?,
                },
                arg.span,
            )?;
        }
        Ok(Expr {
            span,
            kind: ExprKind::Foreign {
                target: Box::new(target),
                kind: if import.kind == vba_foreign::InvokeKind::Get {
                    ForeignKind::Get
                } else {
                    ForeignKind::Call
                },
                member: member.clone(),
                arguments,
            },
        })
    }
    fn inspection_context(&self, value: Expr) -> Expr {
        let mut value = self.value_context(value);
        if let ExprKind::Foreign { kind, .. } = &mut value.kind
            && matches!(*kind, ForeignKind::ValueGet)
        {
            *kind = ForeignKind::InspectGet;
        }
        value
    }
    fn intrinsic_call(
        &mut self,
        function: vba_values::Intrinsic,
        arguments: &[ast::Argument],
        span: Span,
    ) -> Result<Expr> {
        let descriptor = function
            .descriptor()
            .ok_or_else(|| unsupported("intrinsic is not executable", span))?;
        if !function.accepts(arguments.len()) {
            return Err(err("intrinsic argument count", span));
        }
        let extended = arguments
            .iter()
            .any(|argument| argument.name.is_some() || argument.value.is_none())
            || descriptor.minimum_ir >= 8
            || matches!(
                function,
                vba_values::Intrinsic::StrComp
                    | vba_values::Intrinsic::InStr
                    | vba_values::Intrinsic::InStrRev
                    | vba_values::Intrinsic::Replace
                    | vba_values::Intrinsic::Split
                    | vba_values::Intrinsic::Filter
            );
        if !extended {
            let mut values = Vec::new();
            for (index, argument) in arguments.iter().enumerate() {
                let value = argument
                    .value
                    .as_ref()
                    .ok_or_else(|| err("missing intrinsic argument", argument.span))?;
                let mode = if descriptor.variadic {
                    descriptor.variadic_mode
                } else if function == vba_values::Intrinsic::InStr && arguments.len() == 2 {
                    descriptor
                        .parameters
                        .get(index + 1)
                        .map_or(vba_values::IntrinsicArgumentMode::Value, |parameter| {
                            parameter.mode
                        })
                } else {
                    descriptor
                        .parameters
                        .get(index)
                        .map_or(vba_values::IntrinsicArgumentMode::Value, |parameter| {
                            parameter.mode
                        })
                };
                let value = match mode {
                    vba_values::IntrinsicArgumentMode::Value => self.value_expr(value)?,
                    vba_values::IntrinsicArgumentMode::RawVariant
                    | vba_values::IntrinsicArgumentMode::Object => self.expr(value)?,
                };
                let value = if function == vba_values::Intrinsic::VarType {
                    self.inspection_context(value)
                } else {
                    value
                };
                push(&mut values, value, argument.span)?;
            }
            return Ok(Expr {
                span,
                kind: ExprKind::Intrinsic {
                    function,
                    arguments: values,
                    plan: None,
                },
            });
        }
        if descriptor.variadic {
            if function != vba_values::Intrinsic::CallByName {
                return Err(unsupported(
                    "named/omitted variadic intrinsic arguments",
                    span,
                ));
            }
            let mut named_seen = false;
            let mut next_positional = 0usize;
            let mut next_tail = descriptor.parameters.len();
            let mut assigned = vec![false; descriptor.parameters.len()];
            let mut parameter_indexes = Vec::new();
            let mut values = Vec::new();
            let mut modes = Vec::new();
            parameter_indexes
                .try_reserve_exact(arguments.len())
                .map_err(|_| limit(span))?;
            values
                .try_reserve_exact(arguments.len())
                .map_err(|_| limit(span))?;
            modes
                .try_reserve_exact(arguments.len())
                .map_err(|_| limit(span))?;
            for argument in arguments {
                let parameter_index = if let Some(name) = &argument.name {
                    named_seen = true;
                    descriptor
                        .parameters
                        .iter()
                        .position(|parameter| parameter.name.eq_ignore_ascii_case(&name.spelling))
                        .ok_or_else(|| err("unknown intrinsic argument name", argument.span))?
                } else {
                    if named_seen {
                        return Err(err(
                            "positional intrinsic argument after named",
                            argument.span,
                        ));
                    }
                    while assigned.get(next_positional).is_some_and(|used| *used) {
                        next_positional = next_positional.saturating_add(1);
                    }
                    if next_positional < descriptor.parameters.len() {
                        let index = next_positional;
                        next_positional = next_positional.saturating_add(1);
                        index
                    } else {
                        let index = next_tail;
                        next_tail = next_tail.saturating_add(1);
                        index
                    }
                };
                if argument.value.is_none() {
                    return Err(unsupported("omitted CallByName argument", argument.span));
                }
                if parameter_index < descriptor.parameters.len() {
                    let Some(slot) = assigned.get_mut(parameter_index) else {
                        return Err(err("intrinsic argument position", argument.span));
                    };
                    if *slot {
                        return Err(err("duplicate intrinsic argument", argument.span));
                    }
                    *slot = true;
                }
                let mode = descriptor
                    .parameters
                    .get(parameter_index)
                    .map_or(descriptor.variadic_mode, |parameter| parameter.mode);
                let source = argument
                    .value
                    .as_ref()
                    .ok_or_else(|| err("CallByName argument", argument.span))?;
                let expression = match mode {
                    vba_values::IntrinsicArgumentMode::Value => self.value_expr(source)?,
                    vba_values::IntrinsicArgumentMode::RawVariant
                    | vba_values::IntrinsicArgumentMode::Object => self.expr(source)?,
                };
                let expression = if function == vba_values::Intrinsic::VarType {
                    self.inspection_context(expression)
                } else {
                    expression
                };
                push(&mut values, expression, argument.span)?;
                push(&mut modes, mode, argument.span)?;
                push(&mut parameter_indexes, parameter_index, argument.span)?;
            }
            if assigned.iter().any(|used| !used) {
                return Err(err("missing required intrinsic argument", span));
            }
            let mut bindings = vec![vba_values::IntrinsicArgumentBinding::Omitted; arguments.len()];
            for (evaluated, parameter_index) in parameter_indexes.into_iter().enumerate() {
                let binding = bindings
                    .get_mut(parameter_index)
                    .ok_or_else(|| err("intrinsic argument position", span))?;
                *binding = vba_values::IntrinsicArgumentBinding::Evaluated(
                    u16::try_from(evaluated).map_err(|_| limit(span))?,
                );
            }
            return Ok(Expr {
                span,
                kind: ExprKind::Intrinsic {
                    function,
                    arguments: values,
                    plan: Some(IntrinsicCallPlan {
                        bindings,
                        argument_modes: modes,
                        return_variant: descriptor.return_variant,
                    }),
                },
            });
        }
        let mut start_form = false;
        let mut positional_count = 0usize;
        for argument in arguments {
            if let Some(name) = &argument.name {
                if name.spelling.eq_ignore_ascii_case("start") {
                    start_form = true;
                }
            } else {
                positional_count += 1;
                if argument.value.is_none() {
                    start_form = true;
                }
            }
        }
        if function == vba_values::Intrinsic::InStr && positional_count >= 3 {
            start_form = true;
        }
        let mut bindings = Vec::new();
        let mut assigned = Vec::new();
        let mut modes = Vec::new();
        let mut argument_parameters = Vec::new();
        let mut evaluated_count = 0usize;
        bindings
            .try_reserve_exact(descriptor.parameters.len())
            .map_err(|_| limit(span))?;
        assigned
            .try_reserve_exact(descriptor.parameters.len())
            .map_err(|_| limit(span))?;
        for _ in descriptor.parameters {
            bindings.push(vba_values::IntrinsicArgumentBinding::Omitted);
            assigned.push(false);
        }
        let mut named_seen = false;
        let mut positional_slot = 0usize;
        for argument in arguments {
            let parameter_index = if let Some(name) = &argument.name {
                named_seen = true;
                descriptor
                    .parameters
                    .iter()
                    .position(|parameter| parameter.name.eq_ignore_ascii_case(&name.spelling))
                    .ok_or_else(|| err("unknown intrinsic argument name", argument.span))?
            } else {
                if named_seen {
                    return Err(err(
                        "positional intrinsic argument after named",
                        argument.span,
                    ));
                }
                let index = if function == vba_values::Intrinsic::InStr && !start_form {
                    positional_slot.saturating_add(1)
                } else {
                    positional_slot
                };
                positional_slot = positional_slot.saturating_add(1);
                index
            };
            let Some(parameter) = descriptor.parameters.get(parameter_index) else {
                return Err(err("intrinsic argument position", argument.span));
            };
            if assigned.get(parameter_index).copied().unwrap_or(false) {
                return Err(err("duplicate intrinsic argument", argument.span));
            }
            if argument.value.is_none() && parameter.required {
                return Err(err("required intrinsic argument omitted", argument.span));
            }
            if argument.value.is_some() {
                let index = u16::try_from(evaluated_count).map_err(|_| limit(argument.span))?;
                evaluated_count = evaluated_count.saturating_add(1);
                push(&mut modes, parameter.mode, argument.span)?;
                if let Some(binding) = bindings.get_mut(parameter_index) {
                    *binding = vba_values::IntrinsicArgumentBinding::Evaluated(index);
                }
            }
            push(&mut argument_parameters, parameter_index, argument.span)?;
            if let Some(slot) = assigned.get_mut(parameter_index) {
                *slot = true;
            }
        }
        if function == vba_values::Intrinsic::InStr
            && assigned.get(3).copied().unwrap_or(false)
            && !matches!(
                bindings.first(),
                Some(vba_values::IntrinsicArgumentBinding::Evaluated(_))
            )
        {
            return Err(err("InStr compare requires a supplied start", span));
        }
        for (index, parameter) in descriptor.parameters.iter().enumerate() {
            if parameter.required && !assigned.get(index).copied().unwrap_or(false) {
                return Err(err("missing required intrinsic argument", span));
            }
        }
        let mut values = Vec::new();
        for (argument, parameter_index) in arguments.iter().zip(argument_parameters) {
            if let Some(source) = &argument.value {
                let parameter = descriptor
                    .parameters
                    .get(parameter_index)
                    .ok_or_else(|| err("intrinsic parameter layout", argument.span))?;
                let expression = match parameter.mode {
                    vba_values::IntrinsicArgumentMode::Value => self.value_expr(source)?,
                    vba_values::IntrinsicArgumentMode::RawVariant
                    | vba_values::IntrinsicArgumentMode::Object => self.expr(source)?,
                };
                let expression = if function == vba_values::Intrinsic::VarType {
                    self.inspection_context(expression)
                } else {
                    expression
                };
                push(&mut values, expression, argument.span)?;
            }
        }
        Ok(Expr {
            span,
            kind: ExprKind::Intrinsic {
                function,
                arguments: values,
                plan: Some(IntrinsicCallPlan {
                    bindings,
                    argument_modes: modes,
                    return_variant: descriptor.return_variant,
                }),
            },
        })
    }
    fn expr(&mut self, expr: &ast::Expr) -> Result<Expr> {
        self.budget.charge(256, expr.span)?;
        let (target, arguments) = if let ast::ExprKind::Apply {
            target, arguments, ..
        } = &expr.kind
        {
            (target.as_ref(), arguments.as_slice())
        } else {
            (expr, &[][..])
        };
        if let Some(procedure) = self.procedure_alias(target) {
            return Ok(Expr {
                span: expr.span,
                kind: ExprKind::Call {
                    procedure,
                    arguments: self.arguments(procedure, arguments, expr.span)?,
                },
            });
        }
        if let Some(path) = reference_path(expr)
            && path.contains('.')
            && let Some(root) = path.split('.').next()
            && !self.symbols.contains_key(&root.to_ascii_lowercase())
            && !self
                .lookup
                .local
                .contains_key(&(self.signature.module, root.to_ascii_lowercase()))
            && !self.lookup.public.contains_key(&root.to_ascii_lowercase())
            && !self
                .imports
                .iter()
                .any(|i| i.name.eq_ignore_ascii_case(root))
            && let Some(value) = self
                .references
                .constant(&path)
                .map_err(|d| d.at(expr.span))?
        {
            self.budget.charge(256 + payload(value), expr.span)?;
            return Ok(Expr {
                span: expr.span,
                kind: ExprKind::Constant(value.clone()),
            });
        }
        let bound = match &expr.kind {
            ast::ExprKind::New(name) => {
                let class_name = if let Some((project, class)) = name.spelling.split_once('.') {
                    if !project.eq_ignore_ascii_case("VBAProject") {
                        return Err(err("New requires a project class", name.span));
                    }
                    class
                } else {
                    &name.spelling
                };
                let class = self
                    .classes
                    .iter()
                    .find(|c| c.name.eq_ignore_ascii_case(class_name))
                    .ok_or_else(|| err("New requires a project class", name.span))?;
                if class.document {
                    return Err(err(
                        "document instances are host-owned and cannot be constructed with New",
                        name.span,
                    ));
                }
                ExprKind::New(class.module)
            }
            ast::ExprKind::Name(name) => {
                if !self.symbols.contains_key(&name.key())
                    && let Some(class) = self
                        .classes
                        .iter()
                        .find(|c| c.predeclared && c.name.eq_ignore_ascii_case(&name.spelling))
                {
                    return Ok(Expr {
                        span: expr.span,
                        kind: ExprKind::DefaultInstance(class.module),
                    });
                }
                // Project declarations shadow implicit instance members and host globals.
                if !self.symbols.contains_key(&name.key())
                    && (self
                        .lookup
                        .local
                        .contains_key(&(self.signature.module, name.key()))
                        || self.lookup.public.contains_key(&name.key()))
                {
                    let id = self.callee(name)?;
                    if self
                        .signatures
                        .get(id)
                        .is_none_or(|s| s.kind != ast::ProcedureKind::Function)
                    {
                        return Err(err("Sub used as value", expr.span));
                    }
                    let arguments = self.arguments(id, &[], expr.span)?;
                    return Ok(Expr {
                        span: expr.span,
                        kind: ExprKind::Call {
                            procedure: id,
                            arguments,
                        },
                    });
                }
                // Another standard module's Public Const precedes host globals
                // and library functions.
                if let Some(value) = self.exported_constant(name)? {
                    self.budget.charge(256 + payload(&value), name.span)?;
                    return Ok(Expr {
                        span: expr.span,
                        kind: ExprKind::Constant(value),
                    });
                }
                if !self.symbols.contains_key(&name.key())
                    && let Some(import) = self
                        .imports
                        .iter()
                        .find(|i| i.name.eq_ignore_ascii_case(&name.spelling))
                        .cloned()
                {
                    return self.imported(&import, &[], expr.span);
                }
                if !self.symbols.contains_key(&name.key())
                    && !self
                        .lookup
                        .local
                        .contains_key(&(self.signature.module, name.key()))
                    && !self.lookup.public.contains_key(&name.key())
                    && !self
                        .imports
                        .iter()
                        .any(|import| import.name.eq_ignore_ascii_case(&name.spelling))
                    && let Some(function) = vba_values::Intrinsic::from_name(&name.spelling)
                    && function.accepts(0)
                {
                    return self.intrinsic_call(function, &[], expr.span);
                }
                if name.key() == "erl" {
                    return Ok(Expr {
                        span: expr.span,
                        kind: ExprKind::ErrField("erl".into()),
                    });
                }
                match self.symbol(name)? {
                    Symbol::Local(slot) => ExprKind::Local(slot),
                    Symbol::Constant(v) => ExprKind::Constant(v),
                }
            }
            ast::ExprKind::Apply { target, arguments } => {
                if let ast::ExprKind::Member {
                    target: object,
                    name,
                } = &target.kind
                {
                    let vba_shadowed = self.symbols.contains_key("vba")
                        || self
                            .lookup
                            .local
                            .contains_key(&(self.signature.module, "vba".into()))
                        || self.lookup.public.contains_key("vba")
                        || self
                            .imports
                            .iter()
                            .any(|import| import.name.eq_ignore_ascii_case("VBA"))
                        || matches!(&object.kind, ast::ExprKind::Name(name) if self.implicit_me_member(name));
                    if !vba_shadowed
                        && matches!(&object.kind, ast::ExprKind::Name(n) if n.key()=="vba")
                        && let Some(function) = vba_values::Intrinsic::from_name(&name.spelling)
                    {
                        return self.intrinsic_call(function, arguments, expr.span);
                    }
                    return self.foreign(object, name, arguments, ForeignKind::Call, None);
                }
                let ast::ExprKind::Name(name) = &target.kind else {
                    return self.default_member(target, arguments, ForeignKind::DefaultGet, None);
                };
                // Local array indexing and local object default members shadow every global name.
                if let Some(Symbol::Local(slot)) = self.symbols.get(&name.key()).cloned()
                    && let Some(kind) = self.locals.get(slot).and_then(|l| l.array)
                {
                    return Ok(Expr {
                        span: expr.span,
                        kind: ExprKind::Element {
                            slot,
                            kind,
                            indices: self.indices(arguments, expr.span)?,
                        },
                    });
                }
                if let Some(Symbol::Local(slot)) = self.symbols.get(&name.key())
                    && self
                        .locals
                        .get(*slot)
                        .is_some_and(|l| matches!(l.kind, ScalarKind::Object | ScalarKind::Variant))
                {
                    return self.default_member(target, arguments, ForeignKind::DefaultGet, None);
                }
                // Project declarations shadow implicit instance members and host globals.
                if self
                    .lookup
                    .local
                    .contains_key(&(self.signature.module, name.key()))
                    || self.lookup.public.contains_key(&name.key())
                {
                    let id = self.callee(name)?;
                    if self
                        .signatures
                        .get(id)
                        .is_none_or(|s| s.kind != ast::ProcedureKind::Function)
                    {
                        return Err(err("Sub used as value", expr.span));
                    }
                    return Ok(Expr {
                        span: expr.span,
                        kind: ExprKind::Call {
                            procedure: id,
                            arguments: self.arguments(id, arguments, expr.span)?,
                        },
                    });
                }
                // Document-module implicit `Me` members precede host globals.
                if self.implicit_me_member(name) {
                    return self.me_member(&name.spelling, arguments, expr.span);
                }
                if !self.symbols.contains_key(&name.key())
                    && let Some(import) = self
                        .imports
                        .iter()
                        .find(|i| i.name.eq_ignore_ascii_case(&name.spelling))
                        .cloned()
                {
                    return self.imported(&import, arguments, expr.span);
                }
                if !self
                    .lookup
                    .local
                    .contains_key(&(self.signature.module, name.key()))
                    && !self.lookup.public.contains_key(&name.key())
                    && let Some(mut function) = vba_values::Intrinsic::from_name(&name.spelling)
                {
                    if function == vba_values::Intrinsic::Array && self.base == 1 {
                        function = vba_values::Intrinsic::ArrayBaseOne;
                    }
                    if function == vba_values::Intrinsic::ArrayBaseOne {
                        let mut values = Vec::new();
                        for argument in arguments {
                            let value = argument
                                .value
                                .as_ref()
                                .ok_or_else(|| err("missing intrinsic argument", argument.span))?;
                            push(&mut values, self.expr(value)?, argument.span)?;
                        }
                        return Ok(Expr {
                            span: expr.span,
                            kind: ExprKind::Intrinsic {
                                function,
                                arguments: values,
                                plan: None,
                            },
                        });
                    }
                    return self.intrinsic_call(function, arguments, expr.span);
                }
                let id = self.callee(name)?;
                if self
                    .signatures
                    .get(id)
                    .is_none_or(|s| s.kind != ast::ProcedureKind::Function)
                {
                    return Err(err("Sub used as value", expr.span));
                }
                ExprKind::Call {
                    procedure: id,
                    arguments: self.arguments(id, arguments, expr.span)?,
                }
            }
            ast::ExprKind::Parenthesized(value) => return self.expr(value),
            ast::ExprKind::Unary { op, value } => {
                if !["-", "not"].contains(&op.as_str()) {
                    return Err(unsupported("unary operator", expr.span));
                }
                ExprKind::Unary {
                    op: op.clone(),
                    value: Box::new(self.value_expr(value)?),
                }
            }
            ast::ExprKind::Binary { op, left, right } => {
                if op == "like" {
                    return Err(unsupported("Is/Like operator", expr.span));
                }
                ExprKind::Binary {
                    op: op.clone(),
                    left: Box::new(if op == "is" {
                        self.expr(left)?
                    } else {
                        self.value_expr(left)?
                    }),
                    right: Box::new(if op == "is" {
                        self.expr(right)?
                    } else {
                        self.value_expr(right)?
                    }),
                }
            }
            ast::ExprKind::Member { target, name } => {
                if matches!(&target.kind,ast::ExprKind::Name(n) if n.key() == "err") {
                    if !["number", "description", "source"].contains(&name.key().as_str()) {
                        return Err(err("unknown Err property", name.span));
                    }
                    return Ok(Expr {
                        span: expr.span,
                        kind: ExprKind::ErrField(name.key()),
                    });
                }
                return self.foreign(target, name, &[], ForeignKind::Get, None);
            }
            ast::ExprKind::WithReceiver => {
                let slot = *self
                    .with_stack
                    .last()
                    .ok_or_else(|| err("leading dot requires an active With block", expr.span))?;
                ExprKind::Local(slot)
            }
            _ => ExprKind::Constant(literal(expr, self.references, Some(&self.symbols))?),
        };
        Ok(Expr {
            span: expr.span,
            kind: bound,
        })
    }
    fn constant_bounds(
        &mut self,
        dimensions: &[(ast::Expr, ast::Expr)],
    ) -> Result<Vec<(Expr, Expr)>> {
        let mut result = Vec::new();
        for (lower, upper) in dimensions {
            push(
                &mut result,
                (
                    Expr {
                        span: lower.span,
                        kind: ExprKind::Constant(
                            if lower.span == upper.span
                                && matches!(&lower.kind,ast::ExprKind::Number(n) if n=="0")
                            {
                                Value::Integer(i16::from(self.base))
                            } else {
                                literal(lower, self.references, Some(&self.symbols))?
                            },
                        ),
                    },
                    Expr {
                        span: upper.span,
                        kind: ExprKind::Constant(literal(
                            upper,
                            self.references,
                            Some(&self.symbols),
                        )?),
                    },
                ),
                lower.span,
            )?;
        }
        Ok(result)
    }
    fn bounds(&mut self, dimensions: &[(ast::Expr, ast::Expr)]) -> Result<Vec<(Expr, Expr)>> {
        let mut result = Vec::new();
        for (lower, upper) in dimensions {
            push(
                &mut result,
                (
                    if lower.span == upper.span
                        && matches!(&lower.kind,ast::ExprKind::Number(n) if n=="0")
                    {
                        Expr {
                            span: lower.span,
                            kind: ExprKind::Constant(Value::Integer(i16::from(self.base))),
                        }
                    } else {
                        self.expr(lower)?
                    },
                    self.expr(upper)?,
                ),
                lower.span,
            )?;
        }
        Ok(result)
    }
    fn indices(&mut self, arguments: &[ast::Argument], span: Span) -> Result<Vec<Expr>> {
        if arguments.is_empty() || arguments.len() > 8 {
            return Err(err("array rank", span));
        }
        let mut result = Vec::new();
        for arg in arguments {
            if arg.name.is_some() {
                return Err(err("named array index", arg.span));
            }
            let value = arg
                .value
                .as_ref()
                .ok_or_else(|| err("missing array index", arg.span))?;
            push(&mut result, self.expr(value)?, arg.span)?;
        }
        Ok(result)
    }
    fn block(&mut self, body: &[ast::Statement]) -> Result<Vec<Statement>> {
        let mut result = Vec::new();
        for statement in body {
            if let ast::StatementKind::With {
                receiver,
                body,
                end,
            } = &statement.kind
            {
                // The receiver is evaluated once in the enclosing scope and stored in a
                // hidden object slot. Leading-dot members resolve to the innermost slot;
                // the With block never changes `Me` or any active host state.
                let value = self.expr(receiver)?;
                let slot = self.with_receiver_slot(statement.site.span)?;
                self.with_stack.push(slot);
                let bound = self.block(body);
                self.with_stack.pop();
                push(
                    &mut result,
                    Statement {
                        site: statement.site,
                        kind: StatementKind::Assign {
                            slot,
                            value,
                            object: true,
                        },
                    },
                    statement.site.span,
                )?;
                for bound in bound? {
                    let span = bound.site.span;
                    push(&mut result, bound, span)?;
                }
                push(
                    &mut result,
                    Statement {
                        site: *end,
                        kind: StatementKind::Declare,
                    },
                    end.span,
                )?;
                continue;
            }
            if let ast::StatementKind::Declare(declarations) = &statement.kind {
                for declaration in declarations {
                    if let Some(dimensions) = &declaration.dimensions {
                        let slot = self.slot(&declaration.name)?;
                        let kind = self
                            .locals
                            .get(slot)
                            .and_then(|l| l.array)
                            .ok_or_else(|| err("array declaration", declaration.span))?;
                        let dimensions = self.constant_bounds(dimensions)?;
                        push(
                            &mut result,
                            Statement {
                                site: statement.site,
                                kind: StatementKind::ArrayInit {
                                    slot,
                                    kind,
                                    dynamic: dimensions.is_empty(),
                                    dimensions,
                                },
                            },
                            statement.site.span,
                        )?;
                    }
                }
            }
            let bound = self.statement(statement)?;
            push(&mut result, bound, statement.site.span)?;
        }
        Ok(result)
    }
    fn statement(&mut self, statement: &ast::Statement) -> Result<Statement> {
        let site = statement.site;
        let bound = match &statement.kind {
            ast::StatementKind::With { .. } => {
                // `With` blocks are expanded by `block`, which owns their receiver slot.
                return Err(unsupported("With outside block binding", site.span));
            }
            ast::StatementKind::ReDim {
                name,
                dimensions,
                ty,
                preserve,
            } => {
                let slot = self.slot(name)?;
                let element = self
                    .locals
                    .get(slot)
                    .and_then(|l| l.array)
                    .ok_or_else(|| err("ReDim requires declared array", name.span))?;
                if let Some(ty) = ty
                    && (kind(Some(ty), name, self.references)? != element
                        || nominal(Some(ty), self.references)?.as_ref()
                            != self.locals.get(slot).and_then(|l| l.nominal.as_ref()))
                {
                    return Err(err("ReDim element type change", ty.span));
                }
                StatementKind::ReDim {
                    slot,
                    dimensions: self.bounds(dimensions)?,
                    preserve: *preserve,
                }
            }
            ast::StatementKind::Erase(name) => StatementKind::Erase(self.slot(name)?),
            ast::StatementKind::Label(name) => StatementKind::Label(name.clone()),
            ast::StatementKind::GoTo(name) => StatementKind::GoTo(name.clone()),
            ast::StatementKind::OnError {
                target,
                resume_next,
            } => StatementKind::OnError {
                target: target.clone(),
                resume_next: *resume_next,
            },
            ast::StatementKind::Resume { target, next } => StatementKind::Resume {
                target: target.clone(),
                next: *next,
            },
            ast::StatementKind::Declare(_) => StatementKind::Declare,
            ast::StatementKind::Assign {
                target,
                value,
                object,
                ..
            } => {
                if self.procedure_alias(target).is_some() {
                    return Err(err("library function is not writable", target.span));
                }
                if let ast::ExprKind::Apply {
                    target: array,
                    arguments,
                } = &target.kind
                {
                    let write = if *object {
                        ForeignKind::DefaultSet
                    } else {
                        ForeignKind::DefaultLet
                    };
                    if let ast::ExprKind::Member {
                        target: owner,
                        name,
                    } = &array.kind
                    {
                        return Ok(Statement {
                            site,
                            kind: StatementKind::Foreign(self.foreign(
                                owner,
                                name,
                                arguments,
                                if *object {
                                    ForeignKind::Set
                                } else {
                                    ForeignKind::Let
                                },
                                Some(value),
                            )?),
                        });
                    }
                    let ast::ExprKind::Name(name) = &array.kind else {
                        return Ok(Statement {
                            site,
                            kind: StatementKind::Foreign(self.default_member(
                                array,
                                arguments,
                                write,
                                Some(value),
                            )?),
                        });
                    };
                    if !self.symbols.contains_key(&name.key())
                        && self
                            .imports
                            .iter()
                            .any(|i| i.name.eq_ignore_ascii_case(&name.spelling))
                    {
                        if self.imports.iter().any(|i| {
                            i.name.eq_ignore_ascii_case(&name.spelling) && i.member.is_none()
                        }) {
                            return Ok(Statement {
                                site,
                                kind: StatementKind::Foreign(self.default_member(
                                    array,
                                    arguments,
                                    write,
                                    Some(value),
                                )?),
                            });
                        }
                        return Ok(Statement {
                            site,
                            kind: StatementKind::Foreign(self.default_member(
                                target,
                                &[],
                                write,
                                Some(value),
                            )?),
                        });
                    }
                    let slot = self.slot(name)?;
                    if self.locals.get(slot).is_some_and(|l| {
                        l.array.is_none()
                            && matches!(l.kind, ScalarKind::Object | ScalarKind::Variant)
                    }) {
                        return Ok(Statement {
                            site,
                            kind: StatementKind::Foreign(self.default_member(
                                array,
                                arguments,
                                write,
                                Some(value),
                            )?),
                        });
                    }
                    let kind = self
                        .locals
                        .get(slot)
                        .and_then(|l| {
                            l.array
                                .or((l.kind == ScalarKind::Variant).then_some(ScalarKind::Variant))
                        })
                        .ok_or_else(|| err("array required", target.span))?;
                    return Ok(Statement {
                        site,
                        kind: StatementKind::ElementAssign {
                            slot,
                            kind,
                            indices: self.indices(arguments, target.span)?,
                            value: self.expr(value)?,
                            object: *object,
                        },
                    });
                }
                if let ast::ExprKind::Member {
                    target: object_target,
                    name,
                } = &target.kind
                {
                    return Ok(Statement {
                        site,
                        kind: StatementKind::Foreign(self.foreign(
                            object_target,
                            name,
                            &[],
                            if *object {
                                ForeignKind::Set
                            } else {
                                ForeignKind::Let
                            },
                            Some(value),
                        )?),
                    });
                }
                let ast::ExprKind::Name(name) = &target.kind else {
                    return Err(unsupported("nonlocal assignment", target.span));
                };
                if !self.symbols.contains_key(&name.key())
                    && self
                        .imports
                        .iter()
                        .any(|i| i.name.eq_ignore_ascii_case(&name.spelling) && i.member.is_none())
                {
                    return Ok(Statement {
                        site,
                        kind: StatementKind::Foreign(self.default_member(
                            target,
                            &[],
                            if *object {
                                ForeignKind::DefaultSet
                            } else {
                                ForeignKind::DefaultLet
                            },
                            Some(value),
                        )?),
                    });
                }
                let slot = self.slot(name)?;
                if self.locals.get(slot).is_some_and(|l| l.receiver) {
                    return Err(err("Me is read-only", name.span));
                }
                if *object
                    && self
                        .locals
                        .get(slot)
                        .is_none_or(|l| !matches!(l.kind, ScalarKind::Object | ScalarKind::Variant))
                {
                    return Err(err("Set target must be Object or Variant", target.span));
                }
                if !*object
                    && self
                        .locals
                        .get(slot)
                        .is_some_and(|l| l.kind == ScalarKind::Object)
                {
                    return Ok(Statement {
                        site,
                        kind: StatementKind::Foreign(self.default_member(
                            target,
                            &[],
                            ForeignKind::DefaultLet,
                            Some(value),
                        )?),
                    });
                }
                if !*object
                    && self
                        .locals
                        .get(slot)
                        .is_some_and(|l| l.array.is_none() && l.kind == ScalarKind::Variant)
                {
                    return Ok(Statement {
                        site,
                        kind: StatementKind::Foreign(self.default_member(
                            target,
                            &[],
                            ForeignKind::AssignValue,
                            Some(value),
                        )?),
                    });
                }
                StatementKind::Assign {
                    slot,
                    value: if *object {
                        self.expr(value)?
                    } else {
                        self.value_expr(value)?
                    },
                    object: *object,
                }
            }
            ast::StatementKind::FormLifecycle { target, unload } => {
                let member = ast::Name {
                    spelling: if *unload { "VbaClose" } else { "VbaLoad" }.into(),
                    span: site.span,
                };
                let mode = ast::Argument {
                    name: None,
                    span: site.span,
                    value: Some(ast::Expr::integer_literal(site.span, 1)),
                };
                let call = self.foreign(
                    target,
                    &member,
                    if *unload {
                        std::slice::from_ref(&mode)
                    } else {
                        &[]
                    },
                    ForeignKind::Call,
                    None,
                )?;
                StatementKind::Foreign(call)
            }
            ast::StatementKind::RaiseEvent { name, arguments } => {
                let id = self
                    .signatures
                    .iter()
                    .position(|s| {
                        s.event
                            && s.module == self.signature.module
                            && s.name.eq_ignore_ascii_case(&name.spelling)
                    })
                    .ok_or_else(|| err("event not declared in this module", name.span))?;
                if arguments
                    .iter()
                    .any(|a| a.name.is_some() || a.value.is_none())
                {
                    return Err(err("event arguments cannot be named or omitted", site.span));
                }
                StatementKind::Call {
                    procedure: id,
                    arguments: self.arguments(id, arguments, site.span)?,
                }
            }
            ast::StatementKind::Call {
                target, arguments, ..
            } => {
                if let Some(procedure) = self.procedure_alias(target) {
                    return Ok(Statement {
                        site,
                        kind: StatementKind::Call {
                            procedure,
                            arguments: self.arguments(procedure, arguments, site.span)?,
                        },
                    });
                }
                if let ast::ExprKind::Member {
                    target: object,
                    name,
                } = &target.kind
                {
                    if matches!(&object.kind,ast::ExprKind::Name(n) if n.key() == "debug")
                        && name.key() == "print"
                    {
                        let mut values = Vec::new();
                        for arg in arguments {
                            if arg.name.is_some() || arg.value.is_none() {
                                return Err(unsupported("Debug.Print argument form", arg.span));
                            }
                            let value = arg
                                .value
                                .as_ref()
                                .ok_or_else(|| err("Debug.Print argument", arg.span))?;
                            push(&mut values, self.value_expr(value)?, arg.span)?;
                        }
                        return Ok(Statement {
                            site,
                            kind: StatementKind::Foreign(Expr {
                                span: site.span,
                                kind: ExprKind::Intrinsic {
                                    function: vba_values::Intrinsic::DebugPrint,
                                    arguments: values,
                                    plan: None,
                                },
                            }),
                        });
                    }
                    if matches!(&object.kind,ast::ExprKind::Name(n) if n.key() == "err") {
                        if name.key() == "clear" && arguments.is_empty() {
                            return Ok(Statement {
                                site,
                                kind: StatementKind::ErrClear,
                            });
                        }
                        if name.key() == "raise" && (1..=3).contains(&arguments.len()) {
                            let mut values = Vec::new();
                            for arg in arguments {
                                if arg.name.is_some() {
                                    return Err(unsupported("named Err.Raise arguments", arg.span));
                                }
                                let value = if let Some(value) = &arg.value {
                                    self.expr(value)?
                                } else {
                                    Expr {
                                        span: arg.span,
                                        kind: ExprKind::Constant(Value::Empty),
                                    }
                                };
                                push(&mut values, value, arg.span)?;
                            }
                            return Ok(Statement {
                                site,
                                kind: StatementKind::ErrRaise(values),
                            });
                        }
                        return Err(err("invalid Err method", site.span));
                    }
                    return Ok(Statement {
                        site,
                        kind: StatementKind::Foreign(self.foreign(
                            object,
                            name,
                            arguments,
                            ForeignKind::Call,
                            None,
                        )?),
                    });
                }
                let ast::ExprKind::Name(name) = &target.kind else {
                    return Err(unsupported("foreign member call", target.span));
                };
                if name.key() == "randomize"
                    && !self.symbols.contains_key(&name.key())
                    && !self
                        .lookup
                        .local
                        .contains_key(&(self.signature.module, name.key()))
                    && !self.lookup.public.contains_key(&name.key())
                {
                    let expression = self.intrinsic_call(
                        vba_values::Intrinsic::Randomize,
                        arguments,
                        site.span,
                    )?;
                    return Ok(Statement {
                        site,
                        kind: StatementKind::Foreign(expression),
                    });
                }
                // Project declarations shadow implicit instance members and host globals.
                if self
                    .lookup
                    .local
                    .contains_key(&(self.signature.module, name.key()))
                    || self.lookup.public.contains_key(&name.key())
                {
                    let id = self.callee(name)?;
                    return Ok(Statement {
                        site,
                        kind: StatementKind::Call {
                            procedure: id,
                            arguments: self.arguments(id, arguments, site.span)?,
                        },
                    });
                }
                // A project constant shadows host globals and library
                // procedures such as `DoEvents`, and is not callable.
                if self.exported_constant(name)?.is_some() {
                    return Err(err(
                        format!("constant {} is not a procedure", name.spelling),
                        name.span,
                    ));
                }
                // Document-module implicit `Me` members precede host globals.
                if self.implicit_me_member(name) {
                    return Ok(Statement {
                        site,
                        kind: StatementKind::Foreign(self.me_member(
                            &name.spelling,
                            arguments,
                            site.span,
                        )?),
                    });
                }
                if !self.symbols.contains_key(&name.key())
                    && let Some(import) = self
                        .imports
                        .iter()
                        .find(|i| i.name.eq_ignore_ascii_case(&name.spelling))
                        .cloned()
                {
                    return Ok(Statement {
                        site,
                        kind: StatementKind::Foreign(self.imported(&import, arguments, site.span)?),
                    });
                }
                // `MsgBox "Done", vbInformation` and `DoEvents` called as
                // statements discard their result. Other library functions
                // called as statements remain unknown procedures for now.
                if !self.symbols.contains_key(&name.key())
                    && let Some(function) = vba_values::Intrinsic::from_name(&name.spelling)
                    && matches!(
                        function,
                        vba_values::Intrinsic::MsgBox | vba_values::Intrinsic::DoEvents
                    )
                {
                    let expression = self.intrinsic_call(function, arguments, site.span)?;
                    return Ok(Statement {
                        site,
                        kind: StatementKind::Foreign(expression),
                    });
                }
                let id = self.callee(name)?;
                StatementKind::Call {
                    procedure: id,
                    arguments: self.arguments(id, arguments, site.span)?,
                }
            }
            ast::StatementKind::If {
                arms,
                otherwise,
                end,
                ..
            } => {
                let mut bound_arms = Vec::new();
                for arm in arms {
                    push(
                        &mut bound_arms,
                        IfArm {
                            site: arm.site,
                            condition: self.value_expr(&arm.condition)?,
                            body: self.block(&arm.body)?,
                        },
                        site.span,
                    )?;
                }
                StatementKind::If {
                    arms: bound_arms,
                    otherwise: self.block(otherwise)?,
                    end: *end,
                }
            }
            ast::StatementKind::ForEach(loop_) => {
                let counter = self.slot(&loop_.counter)?;
                let control = self
                    .locals
                    .get(counter)
                    .cloned()
                    .ok_or_else(|| err("loop control", site.span))?;
                if control.array.is_some()
                    || !matches!(control.kind, ScalarKind::Variant | ScalarKind::Object)
                {
                    return Err(err("For Each control must be Variant or Object", site.span));
                }
                if loop_
                    .next_counter
                    .as_ref()
                    .is_some_and(|n| n.key() != loop_.counter.key())
                {
                    return Err(err("Next counter mismatch", loop_.next.span));
                }
                let group = self.expr(&loop_.group)?;
                if control.kind != ScalarKind::Variant
                    && matches!(&group.kind,ExprKind::Local(slot) if self.locals.get(*slot).is_some_and(|l|l.array.is_some()))
                {
                    return Err(err("For Each array control must be Variant", site.span));
                }
                if !self.loop_controls.insert(counter) {
                    return Err(err("loop control already in use", site.span));
                }
                self.loop_depth += 1;
                let body = self.block(&loop_.body);
                self.loop_depth -= 1;
                self.loop_controls.remove(&counter);
                StatementKind::ForEach {
                    counter,
                    group,
                    body: body?,
                    next: loop_.next,
                }
            }
            ast::StatementKind::For(loop_) => {
                let counter = self.slot(&loop_.counter)?;
                if self.locals.get(counter).is_none_or(|l| {
                    l.array.is_some()
                        || !matches!(
                            l.kind,
                            ScalarKind::Integer | ScalarKind::Long | ScalarKind::Variant
                        )
                }) {
                    return Err(unsupported(
                        "For counter must be a scalar Integer, Long or Variant",
                        site.span,
                    ));
                }
                if loop_
                    .next_counter
                    .as_ref()
                    .is_some_and(|n| !n.key().eq(&loop_.counter.key()))
                {
                    return Err(err("Next counter mismatch", loop_.next.span));
                }
                // IR 1 first loop slice: positive literal step only; never guess sign/coercion.
                let step = if let Some(step) = &loop_.step {
                    let value = literal(step, self.references, Some(&self.symbols))?;
                    if !matches!(value,Value::Integer(v) if v>0)
                        && !matches!(value,Value::Long(v) if v>0)
                    {
                        return Err(unsupported("nonpositive/nonintegral For step", step.span));
                    }
                    Expr {
                        span: step.span,
                        kind: ExprKind::Constant(value),
                    }
                } else {
                    Expr {
                        span: site.span,
                        kind: ExprKind::Constant(Value::Integer(1)),
                    }
                };
                let start = self.value_expr(&loop_.start)?;
                let limit = self.value_expr(&loop_.limit)?;
                if !self.loop_controls.insert(counter) {
                    return Err(err("loop control already in use", site.span));
                }
                self.loop_depth += 1;
                let body = self.block(&loop_.body);
                self.loop_depth -= 1;
                self.loop_controls.remove(&counter);
                StatementKind::For {
                    counter,
                    start,
                    limit,
                    step: Box::new(step),
                    body: body?,
                    next: loop_.next,
                }
            }
            ast::StatementKind::Do(loop_) => {
                let condition = match &loop_.condition {
                    Some(condition) => Some(self.value_expr(condition)?),
                    None => None,
                };
                self.do_depth += 1;
                let body = self.block(&loop_.body);
                self.do_depth -= 1;
                StatementKind::Do {
                    condition,
                    body: body?,
                    kind: loop_.kind,
                    end: loop_.end,
                }
            }
            ast::StatementKind::Exit(exit) => {
                let valid = match exit {
                    ast::ExitKind::Property => self.signature.property.is_some(),
                    ast::ExitKind::For => self.loop_depth > 0,
                    ast::ExitKind::Do => self.do_depth > 0,
                    ast::ExitKind::Sub => self.signature.kind == ast::ProcedureKind::Sub,
                    ast::ExitKind::Function => self.signature.kind == ast::ProcedureKind::Function,
                };
                if !valid {
                    return Err(err("Exit outside matching context", site.span));
                }
                StatementKind::Exit(*exit)
            }
            ast::StatementKind::Stop => StatementKind::Stop,
            ast::StatementKind::Randomize(number) => {
                let mut arguments = Vec::new();
                if let Some(value) = number {
                    push(
                        &mut arguments,
                        ast::Argument {
                            name: None,
                            value: Some(value.clone()),
                            span: value.span,
                        },
                        value.span,
                    )?;
                }
                let expression =
                    self.intrinsic_call(vba_values::Intrinsic::Randomize, &arguments, site.span)?;
                StatementKind::Foreign(expression)
            }
            ast::StatementKind::FileOpen { path, mode, number } => {
                let mode = match mode {
                    ast::FileOpenMode::Input => "input",
                    ast::FileOpenMode::Output => "output",
                    ast::FileOpenMode::Append => "append",
                };
                let arguments = [
                    ast::Argument {
                        name: None,
                        value: Some(path.clone()),
                        span: path.span,
                    },
                    ast::Argument {
                        name: None,
                        value: Some(ast::Expr::string_literal(site.span, mode)),
                        span: site.span,
                    },
                    ast::Argument {
                        name: None,
                        value: Some(number.clone()),
                        span: number.span,
                    },
                ];
                let expression =
                    self.intrinsic_call(vba_values::Intrinsic::FileOpen, &arguments, site.span)?;
                StatementKind::Foreign(expression)
            }
            ast::StatementKind::FileClose(number) => {
                let arguments = [ast::Argument {
                    name: None,
                    value: Some(number.clone()),
                    span: number.span,
                }];
                let expression =
                    self.intrinsic_call(vba_values::Intrinsic::FileClose, &arguments, site.span)?;
                StatementKind::Foreign(expression)
            }
            ast::StatementKind::FilePrint { number, value }
            | ast::StatementKind::FileWrite { number, value } => {
                let arguments = [
                    ast::Argument {
                        name: None,
                        value: Some(number.clone()),
                        span: number.span,
                    },
                    ast::Argument {
                        name: None,
                        value: Some(value.clone()),
                        span: value.span,
                    },
                ];
                let expression = self.intrinsic_call(
                    if matches!(statement.kind, ast::StatementKind::FileWrite { .. }) {
                        vba_values::Intrinsic::FileWrite
                    } else {
                        vba_values::Intrinsic::FilePrint
                    },
                    &arguments,
                    site.span,
                )?;
                StatementKind::Foreign(expression)
            }
            ast::StatementKind::LineInput { number, target } => {
                let ast::ExprKind::Name(name) = &target.kind else {
                    return Err(unsupported("Line Input target", target.span));
                };
                let slot = self.slot(name)?;
                if self
                    .locals
                    .get(slot)
                    .is_none_or(|local| local.receiver || local.kind == ScalarKind::Object)
                {
                    return Err(unsupported("Line Input target", target.span));
                }
                let arguments = [ast::Argument {
                    name: None,
                    value: Some(number.clone()),
                    span: number.span,
                }];
                let value = self.intrinsic_call(
                    vba_values::Intrinsic::FileLineInput,
                    &arguments,
                    site.span,
                )?;
                StatementKind::Assign {
                    slot,
                    value,
                    object: false,
                }
            }
            ast::StatementKind::MkDir(path) => {
                let arguments = [ast::Argument {
                    name: None,
                    value: Some(path.clone()),
                    span: path.span,
                }];
                let expression =
                    self.intrinsic_call(vba_values::Intrinsic::MkDir, &arguments, site.span)?;
                StatementKind::Foreign(expression)
            }
        };
        Ok(Statement { site, kind: bound })
    }
}

/// Intrinsic constants are fallback names: local, project, imported and
/// referenced declarations are resolved first by `symbol`.
fn intrinsic_constant(name: &str) -> Option<Value> {
    match name {
        "vbusecompareoption" => Some(Value::Integer(-1)),
        "vbbinarycompare" => Some(Value::Integer(0)),
        "vbtextcompare" => Some(Value::Integer(1)),
        "vbdatabasecompare" => Some(Value::Integer(2)),
        "vbuppercase" => Some(Value::Integer(1)),
        "vblowercase" => Some(Value::Integer(2)),
        "vbpropercase" => Some(Value::Integer(3)),
        "vbwide" => Some(Value::Integer(4)),
        "vbnarrow" => Some(Value::Integer(8)),
        "vbkatakana" => Some(Value::Integer(16)),
        "vbhiragana" => Some(Value::Integer(32)),
        "vbunicode" => Some(Value::Integer(64)),
        "vbfromunicode" => Some(Value::Integer(128)),
        // VbMsgBoxStyle
        "vbokonly" => Some(Value::Long(0)),
        "vbokcancel" => Some(Value::Long(1)),
        "vbabortretryignore" => Some(Value::Long(2)),
        "vbyesnocancel" => Some(Value::Long(3)),
        "vbyesno" => Some(Value::Long(4)),
        "vbretrycancel" => Some(Value::Long(5)),
        "vbcritical" => Some(Value::Long(16)),
        "vbquestion" => Some(Value::Long(32)),
        "vbexclamation" => Some(Value::Long(48)),
        "vbinformation" => Some(Value::Long(64)),
        "vbdefaultbutton1" => Some(Value::Long(0)),
        "vbdefaultbutton2" => Some(Value::Long(256)),
        "vbdefaultbutton3" => Some(Value::Long(512)),
        "vbdefaultbutton4" => Some(Value::Long(768)),
        "vbapplicationmodal" => Some(Value::Long(0)),
        "vbsystemmodal" => Some(Value::Long(4096)),
        "vbmsgboxhelpbutton" => Some(Value::Long(16384)),
        "vbmsgboxsetforeground" => Some(Value::Long(65536)),
        "vbmsgboxright" => Some(Value::Long(524288)),
        "vbmsgboxrtlreading" => Some(Value::Long(1048576)),
        // FormShowConstants
        "vbmodal" => Some(Value::Long(1)),
        "vbmodeless" => Some(Value::Long(0)),
        // VbMsgBoxResult
        "vbok" => Some(Value::Long(1)),
        "vbcancel" => Some(Value::Long(2)),
        "vbabort" => Some(Value::Long(3)),
        "vbretry" => Some(Value::Long(4)),
        "vbignore" => Some(Value::Long(5)),
        "vbyes" => Some(Value::Long(6)),
        "vbno" => Some(Value::Long(7)),
        _ => None,
    }
}
pub fn module_name(module: &ast::Module) -> String {
    module
        .attributes
        .iter()
        .find_map(|a| {
            if a.path
                .first()
                .is_some_and(|n| n.spelling.eq_ignore_ascii_case("VB_Name"))
            {
                if let ast::ExprKind::String(name) = &a.value.kind {
                    Some(name.clone())
                } else {
                    None
                }
            } else {
                None
            }
        })
        .unwrap_or_else(|| {
            module
                .source
                .name()
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(module.source.name())
                .split('.')
                .next()
                .unwrap_or(module.source.name())
                .to_owned()
        })
}
fn reference_path(expr: &ast::Expr) -> Option<String> {
    let mut parts = Vec::new();
    let mut current = expr;
    loop {
        if parts.len() >= 3 {
            return None;
        }
        match &current.kind {
            ast::ExprKind::Name(name) => {
                parts.push(name.spelling.as_str());
                break;
            }
            ast::ExprKind::Member { target, name } => {
                parts.push(name.spelling.as_str());
                current = target;
            }
            _ => return None,
        }
    }
    parts.reverse();
    Some(parts.join("."))
}
fn literal(
    expr: &ast::Expr,
    references: &vba_foreign::ReferenceSet,
    symbols: Option<&BTreeMap<String, Symbol>>,
) -> Result<Value> {
    if let Some(path) = reference_path(expr) {
        let root = path
            .split('.')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if let Some(symbol) = symbols.and_then(|s| s.get(&root)) {
            if !path.contains('.')
                && let Symbol::Constant(value) = symbol
            {
                return Ok(value.clone());
            }
            return Err(err("constant expression requires a constant", expr.span));
        }
        if let Some(value) = references.constant(&path).map_err(|d| d.at(expr.span))? {
            return Ok(value.clone());
        }
    }
    Ok(match &expr.kind {
        ast::ExprKind::Parenthesized(value) => return literal(value, references, symbols),
        ast::ExprKind::Unary { op, value } => {
            return vba_runtime::unary(op, &literal(value, references, symbols)?)
                .map_err(|_| err("invalid constant expression", expr.span));
        }
        ast::ExprKind::Binary { op, left, right } => {
            return vba_runtime::binary(
                op,
                &literal(left, references, symbols)?,
                &literal(right, references, symbols)?,
            )
            .map_err(|_| err("invalid constant expression", expr.span));
        }
        ast::ExprKind::Date(raw) => {
            // Excel serial days (VBA epoch 1899-12-30), proleptic Gregorian.
            // Only the date form real workbooks persist in constants
            // (m/d/yyyy) is accepted; time and other locale forms stay
            // fail-closed.
            let parts: Vec<&str> = raw.split('/').collect();
            let [m, d, y] = parts.as_slice() else {
                return Err(unsupported(
                    "date literal form (M2 m/d/yyyy only)",
                    expr.span,
                ));
            };
            let (Ok(month), Ok(day), Ok(year)) =
                (m.parse::<u32>(), d.parse::<u32>(), y.parse::<i32>())
            else {
                return Err(err("invalid date literal", expr.span));
            };
            if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
                return Err(err("invalid date literal", expr.span));
            }
            // Hinnant days_from_civil, shifted from the 1970-01-01 epoch to
            // the VBA serial epoch by +25569 days. month/day are narrowed
            // from validated u32 ranges (1..=12, 1..=31) so the `as i32`
            // casts below are lossless.
            let (month, day) = (month as i32, day as i32);
            let shifted_year = if month <= 2 { year - 1 } else { year };
            let era = shifted_year.div_euclid(400);
            let year_of_era = shifted_year - era * 400;
            let month_shifted = if month > 2 { month - 3 } else { month + 9 };
            let day_of_era = (153 * month_shifted + 2) / 5 + day - 1;
            let unix_days = era * 146_097 + year_of_era * 365 + year_of_era / 4 - year_of_era / 100
                + day_of_era
                - 719_468;
            let serial = f64::from(unix_days + 25569);
            if serial <= 0.0 {
                return Err(err("date literal before VBA epoch", expr.span));
            }
            return Ok(Value::Date(serial));
        }
        ast::ExprKind::Number(raw) => {
            let (digits, suffix) = if raw.ends_with('%') || raw.ends_with('&') {
                (
                    raw.get(..raw.len() - 1)
                        .ok_or_else(|| err("number", expr.span))?,
                    raw.chars().last(),
                )
            } else {
                (raw.as_str(), None)
            };
            // Decimal/exponent literals are exact finite Double values; radix, currency
            // and other suffixed forms need their own profiled cases.
            let floating = suffix.is_none()
                && digits.chars().all(|b: char| {
                    b.is_ascii_digit() || matches!(b, '.' | 'e' | 'E' | 'd' | 'D' | '+' | '-')
                })
                && digits.chars().any(|b: char| b.is_ascii_digit())
                && digits.chars().any(|b: char| !b.is_ascii_digit());
            if floating {
                let number: f64 = digits
                    .replace(['d', 'D'], "e")
                    .parse()
                    .map_err(|_| err("numeric literal out of supported range", expr.span))?;
                if !number.is_finite() {
                    return Err(err("numeric literal out of supported range", expr.span));
                }
                return Ok(Value::Double(if number == 0.0 { 0.0 } else { number }));
            }
            if !digits.bytes().all(|b| b.is_ascii_digit()) {
                return Err(unsupported(
                    "numeric literal form (M2 decimal Integer/Long only)",
                    expr.span,
                ));
            }
            let number = digits
                .parse::<i32>()
                .map_err(|_| err("integer literal out of supported range", expr.span))?;
            if suffix == Some('%') {
                Value::Integer(
                    i16::try_from(number)
                        .map_err(|_| err("Integer literal overflow", expr.span))?,
                )
            } else if suffix == Some('&') {
                Value::Long(number)
            } else if let Ok(n) = i16::try_from(number) {
                Value::Integer(n)
            } else {
                Value::Long(number)
            }
        }
        ast::ExprKind::String(s) => {
            Value::String(VbaString::from_utf8(s).map_err(|e| e.at(expr.span))?)
        }
        ast::ExprKind::Boolean(v) => Value::Boolean(*v),
        ast::ExprKind::Empty => Value::Empty,
        ast::ExprKind::Null => Value::Null,
        ast::ExprKind::Nothing => Value::Nothing,
        _ => return Err(unsupported("constant expression evaluation", expr.span)),
    })
}

fn auto_new_type(
    d: &ast::Declaration,
    references: &vba_foreign::ReferenceSet,
) -> Result<Option<String>> {
    if !d.auto_new {
        return Ok(None);
    }
    let ty = nominal(d.ty.as_ref(), references)?
        .ok_or_else(|| err("As New requires a named project class", d.span))?;
    if !ty.library().eq_ignore_ascii_case("VBAProject") {
        return Err(unsupported("external As New activation", d.span));
    }
    Ok(Some(ty.name().to_owned()))
}
