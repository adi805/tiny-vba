//! Toolkit-independent editor/project state and bounded debugger actions.
//! This layer never opens files, dialogs, network connections or Office documents.
#![forbid(unsafe_code)]
mod code_aids;
mod projection;
pub use projection::CodeProjection;
mod editing;
mod native_forms;
mod native_project_save;
pub use native_forms::NativeFormSave;
pub use native_project_save::NativeProjectSave;
pub use vba_project::Limits as ProjectImportLimits;
pub use vba_project::forms::companion_name as native_form_companion_name;
pub use vba_project::forms::{NativeForm, Resource as NativeFormResource};
mod form_accelerator;
mod form_appearance;
mod form_auto_tab;
mod form_bindings;
mod form_caption_alignment;
mod form_colors;
mod form_font;
mod form_hide_selection;
mod form_text_align;
mod form_word_wrap;
pub use form_font::FormFont;
mod form_combo;
mod form_container;
mod form_controls;
mod form_dynamic;
mod form_focus;
mod form_image;
mod form_keyboard;
mod form_list;
mod form_mouse;
mod form_multiselect;
mod form_numeric;
mod form_project;
mod form_refedit;
mod form_tab_collection;
mod form_tab_state;
mod form_tabs;
mod form_text;
mod form_types;
mod form_window;
pub use form_keyboard::{FormKeyEvent, FormKeyInput, FormKeyResult};
pub use form_mouse::{FormMouseEvent, FormMouseInput};
pub use form_project::{FormInstance, FormListInput, FormNumericInput};
pub mod forms;
mod history;
mod host_calls;
pub use host_calls::{NestedCallResult, SuspendedCall};
mod search;
pub use search::{FindOptions, FindScope, SearchMatch};
mod immediate;
mod metadata;
pub use immediate::EvaluationPolicy;
pub use metadata::{ConstantInfo, ParameterInfo, ReferenceInfo};
mod evaluate;
pub use code_aids::{completion_prefix, editor_byte, editor_text, line_starts, source_byte};
pub use editing::{BlockEdit, EditedBlock, edit_block};
pub use evaluate::{display_value, type_name};
use std::collections::{BTreeMap, BTreeSet};
use vba_compiler::{CompileOptions, compile_modules};
use vba_debug::Controller;
pub use vba_debug::Step;
pub use vba_diagnostics::{Diagnostic, SourceFile, SourceId, Span, StatementId};
pub use vba_foreign::{Host, Import};
use vba_ir::VerifiedProgram;
pub use vba_syntax::ModuleKind;
use vba_syntax::parse;
pub use vba_values::{ObjectRef, ScalarKind, Value, VbaString};
pub use vba_vm::Limits;
use vba_vm::Session;
pub use vba_vm::{
    FrameSnapshot, Handle, HostBinding, HostEventHandler, HostEventParameter, NoHost, Outcome,
    Pause, PauseReason, ReturnValue, SessionInstance,
};
pub type Result<T> = std::result::Result<T, Diagnostic>;
/// Admission ceiling for authored modules. Excel real-world projects exceed the old
/// 64-module budget (a 87-module workbook was rejected), so the bound is 128 while
/// staying well below unbounded growth.
pub const MAX_MODULES: usize = 128;
pub const MAX_PROJECT_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_WATCHES: usize = 64;
pub const FRAME_QUOTA: u32 = 256;
pub const DEMO: &str = "Attribute VB_Name = \"Module1\"\nOption Explicit\n\nPublic Sub Main()\n    Dim counter As Long\n    Dim total As Long\n    counter = 4\n    total = SumTo(counter)\n    Debug.Print total\nEnd Sub\n\nPrivate Function SumTo(ByVal limit As Long) As Long\n    Dim i As Long\n    Dim result As Long\n    For i = 1 To limit\n        result = result + i\n    Next i\n    SumTo = result\nEnd Function\n";
fn error(message: &str) -> Diagnostic {
    Diagnostic::new("VBA_IDE", message)
}
fn document_code_name(text: &str) -> Option<String> {
    let source = SourceFile::new(SourceId(0), "document.cls".into(), text.into()).ok()?;
    let parsed = parse(&source, ModuleKind::Document).ok()?;
    parsed.module.attributes.iter().find_map(|attribute| {
        (attribute.path.len() == 1
            && attribute
                .path
                .first()
                .is_some_and(|name| name.spelling.eq_ignore_ascii_case("VB_Name")))
        .then(|| match &attribute.value.kind {
            vba_syntax::ExprKind::String(value) => Some(value.clone()),
            _ => None,
        })?
    })
}
#[derive(Clone, Debug)]
pub struct Procedure {
    pub name: String,
    pub signature: String,
    pub public: bool,
    pub start: usize,
    pub end: usize,
    pub line: usize,
}
#[derive(Clone, Debug)]
pub struct Module {
    pub kind: ModuleKind,
    pub id: SourceId,
    pub name: String,
    /// Stable VBA identity for a document module, independent of its display/file name.
    pub code_name: Option<String>,
    pub text: String,
    pub caret: usize,
    pub revision: u64,
    pub saved_revision: u64,
    saved_text: String,
    saved_name: String,
    pub breakpoints: BTreeSet<u32>,
    pub procedures: Vec<Procedure>,
    pub syntax_diagnostics: Vec<Diagnostic>,
    symbols: Vec<code_aids::Symbol>,
}
impl Module {
    pub fn dirty(&self) -> bool {
        self.text != self.saved_text || self.name != self.saved_name
    }
    pub fn source(&self) -> Result<SourceFile> {
        SourceFile::new(self.id, self.name.clone(), self.text.clone())
    }
    pub fn line_at(&self, byte: usize) -> usize {
        line_starts(&self.text)
            .take_while(|start| *start <= byte)
            .count()
            .max(1)
    }
    pub fn line_start(&self, line: usize) -> usize {
        if line <= 1 {
            return 0;
        }
        line_starts(&self.text)
            .nth(line - 1)
            .unwrap_or(self.text.len())
    }
    fn refresh(&mut self) {
        self.procedures.clear();
        self.syntax_diagnostics.clear();
        self.symbols.clear();
        if let Ok(source) = self.source() {
            let parsed = match parse(&source, self.kind) {
                Ok(parsed) => parsed,
                Err(diagnostic) => {
                    self.syntax_diagnostics.push(diagnostic);
                    return;
                }
            };
            self.syntax_diagnostics = parsed.diagnostics.clone();
            self.symbols = code_aids::symbols(&parsed.module);
            self.procedures = parsed
                .module
                .procedures
                .iter()
                .filter(|p| !p.event)
                .map(|p| {
                    let start = p.span.start() as usize;
                    Procedure {
                        name: p.name.spelling.clone(),
                        public: p.visibility != vba_syntax::Visibility::Private,
                        signature: source
                            .slice(p.span)
                            .unwrap_or_default()
                            .split(['\r', '\n'])
                            .next()
                            .unwrap_or_default()
                            .into(),
                        start,
                        end: p.span.end() as usize,
                        line: self.line_at(start),
                    }
                })
                .collect();
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Design,
    Running,
    Break,
    Waiting,
    Completed,
    Failed,
    Stale,
}
impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Design => "Design",
            Self::Running => "Running",
            Self::Break => "Break",
            Self::Waiting => "Waiting for host",
            Self::Completed => "Completed",
            Self::Failed => "Error",
            Self::Stale => "Source changed — reset required",
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Compile,
    Run,
    Pause,
    Reset,
    StepInto,
    StepOver,
    StepOut,
    ToggleBreakpoint,
    ClearBreakpoints,
    Save,
    Import,
    Export,
    ReturnToHost,
    CloseProject,
}
impl Action {
    pub fn id(self) -> &'static str {
        match self {
            Self::Compile => "debug.compile",
            Self::Run => "run.continue",
            Self::Pause => "run.break",
            Self::Reset => "run.reset",
            Self::StepInto => "debug.step_into",
            Self::StepOver => "debug.step_over",
            Self::StepOut => "debug.step_out",
            Self::ToggleBreakpoint => "debug.breakpoint",
            Self::ClearBreakpoints => "debug.clear_breakpoints",
            Self::Save => "file.save",
            Self::Import => "file.import",
            Self::Export => "file.export",
            Self::ReturnToHost => "view.host",
            Self::CloseProject => "file.close",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Compile => "Compile Project",
            Self::Run => "Run / Continue",
            Self::Pause => "Break",
            Self::Reset => "Reset",
            Self::StepInto => "Step Into",
            Self::StepOver => "Step Over",
            Self::StepOut => "Step Out",
            Self::ToggleBreakpoint => "Toggle Breakpoint",
            Self::ClearBreakpoints => "Clear All Breakpoints",
            Self::Save => "Save Source",
            Self::Import => "Import File...",
            Self::Export => "Export File...",
            Self::ReturnToHost => "Return to Host",
            Self::CloseProject => "Close Project",
        }
    }
    pub fn shortcut(self) -> &'static str {
        match self {
            Self::Run => "F5",
            Self::Pause => "Ctrl+Break",
            Self::Reset => "",
            Self::StepInto => "F8",
            Self::StepOver => "Shift+F8",
            Self::StepOut => "Ctrl+Shift+F8",
            Self::ToggleBreakpoint => "F9",
            Self::ClearBreakpoints => "Ctrl+Shift+F9",
            Self::Save => "Ctrl+S",
            Self::Import => "Ctrl+M (project)",
            Self::Export => "Ctrl+E",
            Self::ReturnToHost => "Alt+F11",
            _ => "",
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HostRequest {
    NativeForm {
        snapshot: NativeFormSave,
        save: bool,
    },
    Save {
        id: SourceId,
        name: String,
        text: String,
        revision: u64,
    },
    Import,
    RenameDocument {
        id: SourceId,
        revision: u64,
        old_name: String,
        new_name: String,
    },
    Export {
        name: String,
        text: String,
    },
    ReturnToHost,
    ConfirmClose,
}
#[derive(Clone, Debug)]
pub struct ApiMember {
    pub library: String,
    pub owner: String,
    pub name: String,
    pub signature: String,
    pub supported: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchKind {
    Expression,
    BreakWhenTrue,
    BreakWhenChanged,
}
#[derive(Clone, Debug)]
pub struct Watch {
    pub expression: String,
    pub result: std::result::Result<Value, String>,
    pub kind: WatchKind,
    pub procedure: Option<String>,
    pub module: Option<SourceId>,
    previous: Option<(u64, Value)>,
}
#[derive(Clone, Debug)]
pub struct StopLocation {
    pub source: SourceId,
    pub span: Span,
    pub line: usize,
    pub procedure: String,
}
pub struct Ide {
    native_save_owner: std::sync::Arc<()>,
    native_forms: BTreeMap<SourceId, NativeForm>,
    forms: BTreeMap<SourceId, forms::FormDesigner>,
    form_gate: form_project::FormGate,
    pub title: String,
    pub modules: Vec<Module>,
    pub active: usize,
    pub entry: String,
    pub diagnostics: Vec<Diagnostic>,
    pub messages: Vec<String>,
    pub watches: Vec<Watch>,
    pub catalog: Vec<ApiMember>,
    pub selected_frame: usize,
    pub break_on_errors: bool,
    pub break_in_class_modules: bool,
    limits: Limits,
    next_source: u64,
    revision: u64,
    stale: bool,
    controller: Controller,
    session: Option<Session>,
    imports: Vec<Import>,
    reference_bindings: vba_foreign::ReferenceSet,
    type_resolver: Option<std::sync::Arc<dyn vba_foreign::ObjectTypeResolver>>,
    string_comparison_service: Option<std::sync::Arc<dyn vba_runtime::StringComparisonService>>,
    clock_service: Option<std::sync::Arc<dyn vba_runtime::ClockService>>,
    date_conversion_service: Option<std::sync::Arc<dyn vba_runtime::DateConversionService>>,
    intrinsic_context_config: Option<vba_vm::IntrinsicContextConfig>,
    roots: BTreeMap<String, ObjectRef>,
    requests: Vec<HostRequest>,
    temporary_breakpoint: Option<StatementId>,
    session_host: Option<u64>,
    document_event_delivery: bool,
    suspended_host_calls: Vec<host_calls::PendingCall>,
    host_call_results: host_calls::Results,
    bookmarks: BTreeSet<(u64, usize)>,
    navigation: Vec<(SourceId, usize)>,
    pub constants: Vec<ConstantInfo>,
    pub references: Vec<ReferenceInfo>,
    watch_evaluations: u64,
    watch_budget_exhausted: bool,
    undo_edits: Vec<history::EditState>,
    redo_edits: Vec<history::EditState>,
    replaying_edit: bool,
    /// Host-declared result types for host globals (completion metadata only).
    host_types: BTreeMap<String, String>,
    /// Host-declared instance types per document code name (completion metadata only).
    document_types: BTreeMap<String, String>,
    /// Host-declared implicit `Me` members per document module, used for compilation.
    document_members: BTreeMap<String, Vec<String>>,
}
impl Default for Ide {
    fn default() -> Self {
        Self::new()
    }
}
impl Ide {
    pub fn new() -> Self {
        Self {
            forms: BTreeMap::new(),
            native_forms: BTreeMap::new(),
            native_save_owner: std::sync::Arc::new(()),
            form_gate: Default::default(),
            title: "Untitled Project".into(),
            modules: vec![],
            active: 0,
            entry: "Main".into(),
            diagnostics: vec![],
            messages: vec![],
            watches: vec![],
            catalog: vec![],
            selected_frame: 0,
            break_on_errors: false,
            break_in_class_modules: false,
            limits: Limits::default(),
            next_source: 1,
            revision: 0,
            stale: false,
            controller: Controller::new(),
            session: None,
            imports: vec![],
            reference_bindings: vba_foreign::ReferenceSet::default(),
            type_resolver: None,
            string_comparison_service: None,
            clock_service: None,
            date_conversion_service: None,
            intrinsic_context_config: None,
            roots: BTreeMap::new(),
            requests: vec![],
            temporary_breakpoint: None,
            session_host: None,
            document_event_delivery: false,
            suspended_host_calls: Vec::new(),
            host_call_results: Default::default(),
            bookmarks: BTreeSet::new(),
            navigation: Vec::new(),
            constants: Vec::new(),
            references: Vec::new(),
            watch_evaluations: 0,
            watch_budget_exhausted: false,
            undo_edits: Vec::new(),
            redo_edits: Vec::new(),
            replaying_edit: false,
            host_types: BTreeMap::new(),
            document_types: BTreeMap::new(),
            document_members: BTreeMap::new(),
        }
    }
    /// Set bounded VM work limits used by normal launches and idle callback sessions.
    /// The configuration is copied into each session and cannot change a running one.
    pub fn configure_execution_limits(&mut self, limits: Limits) -> Result<()> {
        let positive = limits.instructions > 0
            && limits.slice > 0
            && limits.depth > 0
            && limits.locations > 0
            && limits.stack_entries > 0
            && limits.host_calls > 0
            && limits.host_polls > 0
            && limits.payload > 0
            && limits.callbacks > 0;
        let bounded = limits.instructions <= 1_000_000_000
            && limits.slice <= 1_000_000
            && limits.depth <= 4096
            && limits.locations <= 1_000_000
            && limits.stack_entries <= 4_000_000
            && limits.host_calls <= 1_000_000
            && limits.host_polls <= 4_000_000
            && limits.payload <= 1024 * 1024 * 1024
            && limits.callbacks <= 1_000_000;
        if !positive || !bounded {
            return Err(error(
                "execution limits must be positive and within the IDE safety caps",
            ));
        }
        self.limits = limits;
        Ok(())
    }
    pub fn demo() -> Result<Self> {
        let mut ide = Self::new();
        ide.title = "VBAProject (Standalone)".into();
        ide.add_module("Module1.bas", DEMO)?;
        Ok(ide)
    }
    pub fn mode(&self) -> Mode {
        if self.stale && self.session.is_some() {
            return Mode::Stale;
        }
        match self.session.as_ref().map(Session::outcome) {
            None => Mode::Design,
            Some(Outcome::Yielded) => Mode::Running,
            Some(Outcome::Paused(_)) => Mode::Break,
            Some(Outcome::Waiting)
                if self
                    .session
                    .as_ref()
                    .and_then(Session::pending_host_token)
                    .is_some_and(|token| self.form_gate.releases.contains_key(&token)) =>
            {
                Mode::Running
            }
            Some(Outcome::Waiting) => Mode::Waiting,
            Some(Outcome::Completed(_)) => Mode::Completed,
            Some(Outcome::Failed(_)) => Mode::Failed,
            Some(Outcome::Cancelled) => Mode::Design,
        }
    }
    pub fn active_module(&self) -> Option<&Module> {
        self.modules.get(self.active)
    }
    pub fn active_module_mut(&mut self) -> Option<&mut Module> {
        self.modules.get_mut(self.active)
    }
    pub fn select_module(&mut self, index: usize) -> Result<()> {
        if index >= self.modules.len() {
            return Err(error("unknown module"));
        }
        self.active = index;
        Ok(())
    }
    pub fn import_source_file(&mut self, name: &str, text: &str) -> Result<SourceId> {
        if name.to_ascii_lowercase().ends_with(".frm") {
            self.import_native_form_export(name, text.as_bytes(), 65001, &[])
        } else if name.to_ascii_lowercase().ends_with(".bas")
            || name.to_ascii_lowercase().ends_with(".cls")
        {
            self.add_module(name, text)
        } else {
            Err(error(
                "unsupported source/resource format; choose .bas, .cls or native .frm/.frx",
            ))
        }
    }
    pub fn add_module(&mut self, name: &str, text: &str) -> Result<SourceId> {
        self.add_module_with_kind(
            name,
            text,
            if name.to_ascii_lowercase().ends_with(".cls") {
                ModuleKind::Class
            } else {
                ModuleKind::Standard
            },
        )
    }
    pub fn add_module_with_kind(
        &mut self,
        name: &str,
        text: &str,
        kind: ModuleKind,
    ) -> Result<SourceId> {
        if self.modules.len() >= MAX_MODULES
            || self
                .modules
                .iter()
                .map(|m| m.text.len())
                .sum::<usize>()
                .saturating_add(text.len())
                > MAX_PROJECT_BYTES
        {
            return Err(error("project source budget exceeded"));
        }
        if name.is_empty()
            || name.len() > 128
            || name.contains(['/', '\\', '\0'])
            || self
                .modules
                .iter()
                .any(|m| m.name.eq_ignore_ascii_case(name))
        {
            return Err(error("invalid or duplicate module name"));
        }
        let id = SourceId(self.next_source);
        SourceFile::new(id, name.into(), text.into())?;
        self.next_source = self
            .next_source
            .checked_add(1)
            .ok_or_else(|| error("source identity exhausted"))?;
        let mut module = Module {
            kind,
            id,
            name: name.into(),
            code_name: if kind == ModuleKind::Document {
                document_code_name(text)
            } else {
                None
            },
            text: text.into(),
            caret: 0,
            revision: 0,
            saved_revision: 0,
            saved_text: text.into(),
            saved_name: name.into(),
            breakpoints: BTreeSet::new(),
            procedures: vec![],
            syntax_diagnostics: vec![],
            symbols: vec![],
        };
        module.refresh();
        self.diagnostics.clear();
        self.modules.push(module);
        self.active = self.modules.len().saturating_sub(1);
        self.changed()?;
        Ok(id)
    }
    /// Add a document module while keeping its VBA code name separate from its source name.
    /// Importing the module only stores source; it never runs its procedures or events.
    pub fn add_document_module(
        &mut self,
        source_name: &str,
        code_name: &str,
        text: &str,
    ) -> Result<SourceId> {
        if code_name.is_empty()
            || code_name.len() > 128
            || !code_name.chars().enumerate().all(|(index, ch)| {
                ch == '_' || ch.is_ascii_alphanumeric() && (index > 0 || !ch.is_ascii_digit())
            })
        {
            return Err(error("invalid document code name"));
        }
        let source = SourceFile::new(SourceId(self.next_source), source_name.into(), text.into())?;
        let parsed = parse(&source, ModuleKind::Document)?;
        if !parsed.syntax_valid()
            || document_code_name(text).is_none_or(|found| !found.eq_ignore_ascii_case(code_name))
        {
            return Err(error("document code name must match its VB_Name attribute"));
        }
        let id = self.add_module_with_kind(source_name, text, ModuleKind::Document)?;
        if let Some(module) = self.modules.iter_mut().find(|module| module.id == id) {
            module.code_name = Some(code_name.into());
        }
        Ok(id)
    }
    fn changed(&mut self) -> Result<()> {
        self.revision = self
            .revision
            .checked_add(1)
            .ok_or_else(|| error("source revision exhausted"))?;
        if let Some(session) = &mut self.session {
            session.mark_source_changed();
            self.stale = true;
        }
        self.refresh_watches();
        Ok(())
    }
    pub fn set_text(&mut self, text: String) -> Result<()> {
        let old = self
            .active_module()
            .ok_or_else(|| error("no active module"))?;
        if old.text == text {
            return Ok(());
        }
        if old.kind == ModuleKind::Document && document_code_name(&text) != old.code_name {
            return Err(error("document identity changes require host validation"));
        }
        if text.len() > SourceFile::MAX_BYTES
            || self
                .modules
                .iter()
                .map(|m| m.text.len())
                .sum::<usize>()
                .saturating_sub(old.text.len())
                .saturating_add(text.len())
                > MAX_PROJECT_BYTES
        {
            return Err(error("source budget exceeded"));
        }
        let source = old.id;
        let edit = editing::SourceEditMap::new(&old.text, &text);
        let lines = line_starts(&text).collect::<Vec<_>>();
        let bookmarks = self
            .bookmarks
            .iter()
            .filter(|(id, _)| *id == source.0)
            .filter_map(|(_, at)| {
                let byte = edit.position(*at)?;
                if byte > text.len() {
                    return None;
                }
                lines
                    .get(
                        lines
                            .partition_point(|line| *line <= byte)
                            .saturating_sub(1),
                    )
                    .copied()
                    .map(|at| (source.0, at))
            })
            .collect::<Vec<_>>();
        let navigation = self
            .navigation
            .iter()
            .filter_map(|(id, at)| {
                if *id != source {
                    Some((*id, *at))
                } else {
                    edit.position(*at)
                        .filter(|at| text.is_char_boundary(*at))
                        .map(|at| (*id, at))
                }
            })
            .collect::<Vec<_>>();
        self.record_edit()?;
        let module = self
            .active_module_mut()
            .ok_or_else(|| error("no active module"))?;
        module.text = text;
        module.revision = module
            .revision
            .checked_add(1)
            .ok_or_else(|| error("buffer revision exhausted"))?;
        module.caret = module.caret.min(module.text.len());
        let had_breakpoints = !module.breakpoints.is_empty();
        module.breakpoints.clear();
        module.refresh();
        if had_breakpoints {
            self.message("Source changed: breakpoints cleared; set them against the new revision.");
        }
        self.bookmarks.retain(|(id, _)| *id != source.0);
        self.bookmarks.extend(bookmarks);
        self.navigation = navigation;
        self.diagnostics.clear();
        self.changed()
    }
    pub fn mark_saved(&mut self, id: SourceId, revision: u64) -> Result<()> {
        if let Some(original) = self.native_form(id)
            && (self
                .modules
                .iter()
                .find(|m| m.id == id)
                .is_some_and(|m| m.text != original.source)
                || self.forms.get(&id).is_some_and(|f| f.dirty()))
        {
            return Err(error(
                "native form edits require a native encoder; save acknowledgment refused",
            ));
        }
        let module = self
            .modules
            .iter_mut()
            .find(|m| m.id == id)
            .ok_or_else(|| error("unknown module"))?;
        if module.revision != revision {
            return Err(error("source changed during save; still modified"));
        }
        module.saved_revision = revision;
        module.saved_text = module.text.clone();
        module.saved_name = module.name.clone();
        if let Some(form) = self.forms.get_mut(&id) {
            form.mark_saved();
        }
        Ok(())
    }
    pub fn take_requests(&mut self) -> Vec<HostRequest> {
        std::mem::take(&mut self.requests)
    }
    /// Consume ByRef values written by the oldest completed host-scheduled callback.
    pub fn take_callback_outputs(&mut self) -> Option<Vec<(usize, Value)>> {
        self.session.as_mut()?.take_callback_outputs()
    }
    /// Discard callback outputs from earlier host operations before delivering a new event.
    pub fn clear_callback_outputs(&mut self) {
        if let Some(session) = &mut self.session {
            session.clear_callback_outputs();
        }
    }
    pub fn configure_host(
        &mut self,
        imports: Vec<Import>,
        roots: BTreeMap<String, ObjectRef>,
        catalog: Vec<ApiMember>,
    ) -> Result<()> {
        if self.session.is_some() {
            return Err(error("reset before changing the host configuration"));
        }
        vba_foreign::validate_imports(&imports)?;
        if catalog.len() > 4096 {
            return Err(error("API catalogue budget exceeded"));
        }
        self.imports = imports;
        self.roots = roots;
        self.catalog = catalog;
        Ok(())
    }
    /// Declare the host's document context. `document_members` supplies the eligible
    /// implicit `Me` member names per document module (keyed by `VB_Name`, used for
    /// compilation); `document_types` declares the instance catalogue type per document
    /// code name and `host_types` the result type of each host global, both used for
    /// read-only completion metadata. Declaring a member or type never lets code aids
    /// invoke anything, and entries must be identifiers the host actually supports.
    pub fn configure_document_context(
        &mut self,
        document_members: BTreeMap<String, Vec<String>>,
        document_types: BTreeMap<String, String>,
        host_types: BTreeMap<String, String>,
    ) -> Result<()> {
        if self.session.is_some() {
            return Err(error("reset before changing the document context"));
        }
        let valid_identifier = |name: &str| -> bool {
            !name.is_empty()
                && name.len() <= 255
                && name.chars().enumerate().all(|(index, c)| {
                    c == '_' || (c.is_ascii_alphanumeric() && (index > 0 || !c.is_ascii_digit()))
                })
        };
        if document_members.len() > 256 || document_types.len() > 256 || host_types.len() > 256 {
            return Err(error("document context budget exceeded"));
        }
        let mut payload = 0usize;
        for (module, members) in &document_members {
            payload = payload.saturating_add(module.len());
            if !valid_identifier(module) || members.len() > 256 {
                return Err(error("invalid document member metadata"));
            }
            for member in members {
                payload = payload.saturating_add(member.len());
                if !valid_identifier(member) {
                    return Err(error("invalid document member name"));
                }
            }
        }
        for map in [&document_types, &host_types] {
            for (name, ty) in map {
                payload = payload.saturating_add(name.len()).saturating_add(ty.len());
                if !valid_identifier(name) || ty.is_empty() || ty.len() > 256 {
                    return Err(error("invalid host type metadata"));
                }
            }
        }
        if payload > 1_048_576 {
            return Err(error("document context payload limit"));
        }
        let fold = |map: BTreeMap<String, String>| -> BTreeMap<String, String> {
            map.into_iter()
                .map(|(name, ty)| (name.to_ascii_lowercase(), ty))
                .collect()
        };
        self.document_members = document_members
            .iter()
            .map(|(module, members)| {
                (
                    module.to_ascii_lowercase(),
                    members
                        .iter()
                        .map(|member| member.to_ascii_lowercase())
                        .collect(),
                )
            })
            .collect();
        self.document_types = fold(document_types);
        self.host_types = fold(host_types);
        Ok(())
    }
    pub fn message(&mut self, text: impl Into<String>) {
        if self.messages.len() >= 256 {
            self.messages.remove(0);
        }
        let mut text = text.into();
        if text.len() > 4096 {
            let cut = text
                .char_indices()
                .map(|(i, _)| i)
                .take_while(|i| *i <= 4096)
                .last()
                .unwrap_or(0);
            text.truncate(cut);
        }
        self.messages.push(text);
    }
    pub fn enabled(&self, action: Action) -> bool {
        match action {
            Action::Run => {
                !self.modules.is_empty()
                    && !matches!(self.mode(), Mode::Running | Mode::Waiting | Mode::Stale)
            }
            Action::Compile => {
                !self.modules.is_empty()
                    && !matches!(
                        self.mode(),
                        Mode::Running | Mode::Waiting | Mode::Break | Mode::Stale
                    )
            }
            Action::Pause => matches!(self.mode(), Mode::Running),
            Action::Reset => self.session.is_some(),
            Action::StepInto => {
                matches!(
                    self.mode(),
                    Mode::Break | Mode::Design | Mode::Completed | Mode::Failed
                ) && !self.modules.is_empty()
                    && self
                        .pause()
                        .is_none_or(|p| p.reason != vba_vm::PauseReason::Fault)
            }
            Action::StepOver | Action::StepOut => {
                self.mode() == Mode::Break
                    && self
                        .pause()
                        .is_some_and(|p| p.reason != vba_vm::PauseReason::Fault)
            }
            Action::ToggleBreakpoint => !self.modules.is_empty() && !self.stale,
            Action::ClearBreakpoints => self.modules.iter().any(|m| !m.breakpoints.is_empty()),
            Action::Save | Action::Export => !self.modules.is_empty(),
            _ => true,
        }
    }
    fn compile(&mut self) -> Result<VerifiedProgram> {
        let modules = self.form_modules()?;
        let references = self.form_references()?;
        let class_interfaces = self.form_interfaces(&references)?;
        compile_modules(
            &modules,
            &CompileOptions {
                entry: self.entry.clone(),
                revision: format!("ide-{}", self.revision),
                capabilities: vba_vm::capabilities(),
                imports: self.form_imports(),
                references,
                class_runtime_names: self.form_runtime_names(&class_interfaces),
                class_interfaces,
                procedure_aliases: self.form_procedure_aliases(),
                document_members: self.document_members.clone(),
                generated_code: self.generated_code(&modules),
                ..Default::default()
            },
        )
    }
    /// Compile all authored modules with a temporary standard entry point for a session that
    /// will only deliver a host-authorized document callback. The callback itself is selected
    /// later by document code name; private document handlers are not compiler entry points.
    fn compile_idle_document_callback(&self) -> Result<VerifiedProgram> {
        let mut modules = self.form_modules()?;
        let suffix = (0..=MAX_MODULES)
            .find(|suffix| {
                let entry = format!("TinyVbaIdleEntry{suffix}");
                let module_name = format!("TinyVbaIdleHost{suffix}");
                modules.iter().all(|module| {
                    module
                        .module
                        .procedures
                        .iter()
                        .all(|procedure| !procedure.name.spelling.eq_ignore_ascii_case(&entry))
                        && module.module.attributes.iter().all(|attribute| {
                            !attribute.path.first().is_some_and(|name| name.spelling.eq_ignore_ascii_case("VB_Name"))
                                || !matches!(&attribute.value.kind, vba_syntax::ExprKind::String(name) if name.eq_ignore_ascii_case(&module_name))
                        })
                })
            })
            .ok_or_else(|| error("temporary document callback entry name budget"))?;
        let entry = format!("TinyVbaIdleEntry{suffix}");
        let module_name = format!("TinyVbaIdleHost{suffix}");
        let source = SourceFile::new(
            SourceId(u64::MAX - 4),
            format!("{module_name}.bas"),
            format!("Attribute VB_Name = \"{module_name}\"\nPublic Sub {entry}()\nEnd Sub\n"),
        )?;
        let parsed = parse(&source, ModuleKind::Standard)?;
        if let Some(diagnostic) = parsed.diagnostics.first() {
            return Err(diagnostic.clone());
        }
        modules
            .try_reserve(1)
            .map_err(|_| error("temporary callback module allocation budget"))?;
        modules.push(parsed);
        let references = self.form_references()?;
        let class_interfaces = self.form_interfaces(&references)?;
        compile_modules(
            &modules,
            &CompileOptions {
                entry,
                revision: format!("ide-{}-idle-callback", self.revision),
                capabilities: vba_vm::capabilities(),
                imports: self.form_imports(),
                references,
                class_runtime_names: self.form_runtime_names(&class_interfaces),
                class_interfaces,
                procedure_aliases: self.form_procedure_aliases(),
                document_members: self.document_members.clone(),
                generated_code: self.generated_code(&modules),
                ..Default::default()
            },
        )
    }
    fn bind_breakpoints(
        controller: &mut Controller,
        modules: &[Module],
        session: &Session,
    ) -> Result<()> {
        for module in modules {
            for byte in &module.breakpoints {
                for checkpoint in session
                    .program()
                    .program()
                    .procedures
                    .iter()
                    .flat_map(|procedure| &procedure.checkpoints)
                    .filter(|checkpoint| {
                        checkpoint.visible
                            && checkpoint.span.source() == module.id
                            && checkpoint.span.start() == *byte
                    })
                {
                    controller.set_breakpoint(
                        session,
                        &session.program().program().revision,
                        checkpoint.statement,
                    )?;
                }
            }
        }
        Ok(())
    }
    fn launch(&mut self, host: &mut impl Host, step: bool) -> Result<()> {
        let program = self.compile()?;
        let mut roots = self.roots.clone();
        if self.form_services_requested() {
            roots.insert(
                "VbaFormsGate".into(),
                ObjectRef {
                    host: host.identity(),
                    object: u64::MAX,
                    generation: u64::MAX,
                },
            );
        }
        let binding =
            if self.form_imports().is_empty() && roots.is_empty() && self.type_resolver.is_none() {
                None
            } else {
                Some(HostBinding::for_program(&program, host.identity(), roots)?)
            };
        let mut session = Session::new_with_type_resolver(
            program,
            1,
            vec![],
            binding,
            self.limits.clone(),
            self.type_resolver.clone(),
        )?;
        if let (Some(service), Some(context)) = (
            self.string_comparison_service.clone(),
            self.intrinsic_context_config.clone(),
        ) {
            session.set_string_comparison_service(service, context)?;
        }
        if let Some(service) = self.clock_service.clone() {
            session.set_clock_service(service)?;
        }
        if let Some(service) = self.date_conversion_service.clone() {
            session.set_date_conversion_service(service)?;
        }
        if !self.stale
            && self.session_host == Some(host.identity())
            && let Some(previous) = &self.session
        {
            session.restore_project(previous.project_state()?)?;
        }
        session.set_break_on_error(self.break_on_errors);
        session.set_break_in_class_modules(self.break_in_class_modules);
        self.controller = Controller::new();
        self.watch_evaluations = 0;
        self.watch_budget_exhausted = false;
        for watch in &mut self.watches {
            watch.previous = None;
        }
        self.temporary_breakpoint = None;
        Self::bind_breakpoints(&mut self.controller, &self.modules, &session)?;
        if step {
            session.request_pause();
        }
        self.session = Some(session);
        self.session_host = Some(host.identity());
        self.suspended_host_calls.clear();
        self.host_call_results.clear();
        self.document_event_delivery = false;
        self.stale = false;
        self.selected_frame = 0;
        self.diagnostics.clear();
        self.messages.clear();
        Ok(())
    }
    pub fn dispatch(&mut self, action: Action, host: &mut impl Host) -> Result<()> {
        if !self.form_services_requested() && !self.form_services_active() {
            return self.dispatch_unwrapped(action, host);
        }
        self.form_gate.components = self
            .forms
            .values()
            .map(|designer| designer.form().name.clone())
            .collect();
        let mut gate = std::mem::take(&mut self.form_gate);
        let result = self.dispatch_unwrapped(
            action,
            &mut form_project::FormHost {
                host,
                gate: &mut gate,
            },
        );
        self.form_gate = gate;
        result
    }
    fn dispatch_unwrapped(&mut self, action: Action, host: &mut impl Host) -> Result<()> {
        if !self.enabled(action) {
            return Err(error("command unavailable in the current execution state"));
        }
        let result = self.dispatch_inner(action, host);
        if let Err(diagnostic) = &result {
            self.diagnostics = vec![diagnostic.clone()];
            self.navigate_diagnostic(diagnostic);
        }
        result
    }
    fn dispatch_inner(&mut self, action: Action, host: &mut impl Host) -> Result<()> {
        match action {
            Action::Compile => {
                self.compile()?;
                self.diagnostics.clear();
                self.message("Project compiled successfully.");
            }
            Action::Run => {
                if self.mode() == Mode::Break {
                    let session = self.session.as_mut().ok_or_else(|| error("no session"))?;
                    self.controller.continue_execution(session)?;
                } else {
                    self.launch(host, false)?;
                }
            }
            Action::StepInto | Action::StepOver | Action::StepOut => {
                if self.mode() != Mode::Break {
                    self.launch(host, true)?;
                } else {
                    let step = match action {
                        Action::StepOver => Step::Over,
                        Action::StepOut => Step::Out,
                        _ => Step::Into,
                    };
                    let session = self.session.as_mut().ok_or_else(|| error("no session"))?;
                    self.controller.step(session, step)?;
                }
            }
            Action::Pause => {
                if let Some(s) = &mut self.session {
                    self.controller.request_pause(s);
                }
            }
            Action::Reset => {
                if let Some(s) = &mut self.session {
                    s.cancel(host)?;
                }
                self.session = None;
                self.suspended_host_calls.clear();
                self.host_call_results.clear();
                self.document_event_delivery = false;
                self.controller = Controller::new();
                self.stale = false;
                self.selected_frame = 0;
                self.temporary_breakpoint = None;
                self.refresh_watches();
                self.message("Execution reset. Host changes are retained.");
            }
            Action::ToggleBreakpoint => {
                let byte = self.active_module().map_or(0, |m| m.caret);
                self.toggle_breakpoint_at(byte)?;
            }
            Action::ClearBreakpoints => {
                for m in &mut self.modules {
                    m.breakpoints.clear();
                }
                self.controller = Controller::new();
            }
            Action::Save
                if self
                    .active_module()
                    .is_some_and(|m| self.native_form(m.id).is_some()) =>
            {
                let id = self
                    .active_module()
                    .ok_or_else(|| error("no native form"))?
                    .id;
                self.requests.push(HostRequest::NativeForm {
                    snapshot: self.export_native_form(id)?,
                    save: true,
                });
            }
            Action::Export
                if self
                    .active_module()
                    .is_some_and(|m| self.native_form(m.id).is_some()) =>
            {
                let id = self
                    .active_module()
                    .ok_or_else(|| error("no native form"))?
                    .id;
                self.requests.push(HostRequest::NativeForm {
                    snapshot: self.export_native_form(id)?,
                    save: false,
                });
            }
            Action::Save => {
                let m = self
                    .active_module()
                    .ok_or_else(|| error("no active module"))?;
                self.requests.push(HostRequest::Save {
                    id: m.id,
                    name: m.name.clone(),
                    text: m.text.clone(),
                    revision: m.revision,
                });
            }
            Action::Import => self.requests.push(HostRequest::Import),
            Action::Export => {
                let m = self
                    .active_module()
                    .ok_or_else(|| error("no active module"))?;
                self.requests.push(HostRequest::Export {
                    name: m.name.clone(),
                    text: m.text.clone(),
                });
            }
            Action::ReturnToHost => self.requests.push(HostRequest::ReturnToHost),
            Action::CloseProject => self.requests.push(HostRequest::ConfirmClose),
        }
        Ok(())
    }
    pub fn close(&mut self, host: &mut impl Host, discard_modified: bool) -> Result<()> {
        if !self.form_services_requested() && !self.form_services_active() {
            return self.close_unwrapped(host, discard_modified);
        }
        self.form_gate.components = self
            .forms
            .values()
            .map(|designer| designer.form().name.clone())
            .collect();
        let mut gate = std::mem::take(&mut self.form_gate);
        let result = self.close_unwrapped(
            &mut form_project::FormHost {
                host,
                gate: &mut gate,
            },
            discard_modified,
        );
        self.form_gate = gate;
        result
    }
    fn close_unwrapped(&mut self, host: &mut impl Host, discard_modified: bool) -> Result<()> {
        if !discard_modified
            && (self.modules.iter().any(Module::dirty) || self.has_modified_forms())
        {
            return Err(error("modified source requires save or explicit discard"));
        }
        if let Some(s) = &mut self.session {
            s.disconnect(host)?;
        }
        self.session = None;
        self.suspended_host_calls.clear();
        self.host_call_results.clear();
        self.document_event_delivery = false;
        self.modules.clear();
        self.forms.clear();
        self.native_forms.clear();
        self.native_save_owner = std::sync::Arc::new(());
        self.controller = Controller::new();
        self.stale = false;
        self.refresh_watches();
        Ok(())
    }
    /// Inspect live WithEvents subscriptions without invoking any host member.
    pub fn host_event_handlers(
        &mut self,
        publisher: ObjectRef,
        event: &str,
        parameters: &[HostEventParameter],
        host: &impl Host,
    ) -> Result<Vec<HostEventHandler>> {
        if self.stale || !matches!(self.mode(), Mode::Completed | Mode::Waiting) {
            return Err(error("host events require a completed current invocation"));
        }
        self.session
            .as_mut()
            .ok_or_else(|| error("no project session"))?
            .host_event_handlers(publisher, event, parameters, host)
    }
    pub fn dispatch_host_event_handler(
        &mut self,
        handler: &HostEventHandler,
        arguments: Vec<Value>,
        host: &mut impl Host,
    ) -> Result<()> {
        if self.session_host != Some(host.identity())
            || self.stale
            || self.mode() != Mode::Completed
        {
            return Err(error("host event identity/lifecycle mismatch"));
        }
        let session = self
            .session
            .as_mut()
            .ok_or_else(|| error("no project session"))?;
        session.schedule_host_event_handler(handler, arguments)?;
        session.start_next_callback(host)?;
        self.selected_frame = 0;
        self.tick(host)
    }
    pub fn dispatch_instance_event(
        &mut self,
        project_object: &str,
        handler: &str,
        arguments: Vec<Value>,
        host: &mut impl Host,
    ) -> Result<()> {
        if self.session_host != Some(host.identity()) {
            return Err(error("instance event host identity mismatch"));
        }
        if self.stale || !matches!(self.mode(), Mode::Completed) {
            return Err(error(
                "instance events require a completed current invocation",
            ));
        }
        let session = self
            .session
            .as_mut()
            .ok_or_else(|| error("no project session"))?;
        let object = session.project_object(project_object)?;
        session.schedule_instance_callback(object, handler, arguments)?;
        session.start_next_callback(host)?;
        self.selected_frame = 0;
        self.tick(host)
    }
    /// Deliver one host-authorized callback to a document module selected by VBA code name.
    /// The current invocation must be terminal; events are never run during source import.
    pub fn dispatch_document_event(
        &mut self,
        code_name: &str,
        handler: &str,
        arguments: Vec<Value>,
        host: &mut impl Host,
    ) -> Result<()> {
        self.dispatch_document_event_for_owner(code_name, handler, arguments, None, host)
    }
    /// Prepare an idle project for explicit event discovery, without executing user code.
    pub fn prepare_host_events(&mut self, host: &mut impl Host) -> Result<()> {
        self.prepare_host_event_context(None, host)
    }
    fn prepare_host_event_context(
        &mut self,
        owner: Option<ObjectRef>,
        host: &mut impl Host,
    ) -> Result<()> {
        if self
            .session_host
            .is_some_and(|identity| identity != host.identity())
        {
            return Err(error("document event host identity mismatch"));
        }
        if self.stale || !matches!(self.mode(), Mode::Completed | Mode::Design) {
            return Err(error(
                "document events require an idle or completed project",
            ));
        }
        if self.session.is_none() {
            let program = self.compile_idle_document_callback()?;
            let mut roots = self.roots.clone();
            if self.form_services_requested() {
                roots.insert(
                    "VbaFormsGate".into(),
                    ObjectRef {
                        host: host.identity(),
                        object: u64::MAX,
                        generation: u64::MAX,
                    },
                );
            }
            let binding = if owner.is_none()
                && self.form_imports().is_empty()
                && roots.is_empty()
                && self.type_resolver.is_none()
            {
                None
            } else {
                Some(HostBinding::for_program(&program, host.identity(), roots)?)
            };
            self.session = Some(Session::new_idle_with_type_resolver(
                program,
                1,
                binding,
                self.limits.clone(),
                self.type_resolver.clone(),
            )?);
            if let (Some(service), Some(context)) = (
                self.string_comparison_service.clone(),
                self.intrinsic_context_config.clone(),
            ) && let Some(session) = self.session.as_mut()
            {
                session.set_string_comparison_service(service, context)?;
            }
            if let Some(service) = self.clock_service.clone()
                && let Some(session) = self.session.as_mut()
            {
                session.set_clock_service(service)?;
            }
            if let Some(service) = self.date_conversion_service.clone()
                && let Some(session) = self.session.as_mut()
            {
                session.set_date_conversion_service(service)?;
            }
            self.session_host = Some(host.identity());
            self.controller = Controller::new();
            let session = self
                .session
                .as_mut()
                .ok_or_else(|| error("idle session was not created"))?;
            session.set_break_on_error(self.break_on_errors);
            session.set_break_in_class_modules(self.break_in_class_modules);
            Self::bind_breakpoints(&mut self.controller, &self.modules, session)?;
            self.watch_evaluations = 0;
            self.watch_budget_exhausted = false;
            for watch in &mut self.watches {
                watch.previous = None;
            }
            self.temporary_breakpoint = None;
            self.selected_frame = 0;
            self.diagnostics.clear();
            self.messages.clear();
        }
        Ok(())
    }
    /// Deliver a document callback with its host-owned workbook/worksheet object as `Me`'s
    /// forwarding target. The host handle must use the active host identity.
    pub fn dispatch_document_event_for_owner(
        &mut self,
        code_name: &str,
        handler: &str,
        arguments: Vec<Value>,
        owner: Option<ObjectRef>,
        host: &mut impl Host,
    ) -> Result<()> {
        self.prepare_host_event_context(owner, host)?;
        let session = self
            .session
            .as_mut()
            .ok_or_else(|| error("no project session"))?;
        session.schedule_document_callback_with_owner(code_name, handler, arguments, owner)?;
        session.start_next_callback(host)?;
        self.document_event_delivery = true;
        self.selected_frame = 0;
        self.tick(host)
    }
    pub fn tick(&mut self, host: &mut impl Host) -> Result<()> {
        if !self.form_services_active() {
            self.tick_core(host)?;
            return self.tick_document_event(host);
        }
        self.update_form_waits()?;
        if let Some(token) = self
            .session
            .as_ref()
            .filter(|s| matches!(s.outcome(), Outcome::Waiting))
            .and_then(Session::pending_host_token)
            && self.form_gate.waits.contains_key(&token)
            && !self.form_gate.ready.contains(&token)
        {
            return Ok(());
        }
        self.form_gate.components = self
            .forms
            .values()
            .map(|designer| designer.form().name.clone())
            .collect();
        let mut gate = std::mem::take(&mut self.form_gate);
        let mut wrapped = form_project::FormHost {
            host,
            gate: &mut gate,
        };
        let result = (|| {
            self.tick_core(&mut wrapped)?;
            self.tick_document_event(&mut wrapped)
        })();
        self.form_gate = gate;
        result
    }
    fn tick_document_event(&mut self, host: &mut impl Host) -> Result<()> {
        if !self.document_event_delivery || !matches!(self.mode(), Mode::Completed) {
            return Ok(());
        }
        let session = self
            .session
            .as_mut()
            .ok_or_else(|| error("no project session"))?;
        if session.pending_callbacks() == 0 {
            self.document_event_delivery = false;
            return Ok(());
        }
        session.start_next_callback(host)?;
        self.tick_core(host)?;
        if matches!(self.mode(), Mode::Completed)
            && self
                .session
                .as_ref()
                .is_some_and(|session| session.pending_callbacks() == 0)
        {
            self.document_event_delivery = false;
        }
        Ok(())
    }
    fn tick_core(&mut self, host: &mut impl Host) -> Result<()> {
        if self.stale {
            return Ok(());
        }
        let Some(session) = &mut self.session else {
            return Ok(());
        };
        let previous = match session.outcome() {
            Outcome::Yielded => 0,
            Outcome::Waiting => 1,
            _ => 2,
        };
        if previous == 2 {
            return Ok(());
        }
        let outcome = if previous == 1 {
            session.resume_host(host)?
        } else {
            let quota = FRAME_QUOTA.min(session.limits().slice);
            session.run_slice_inspected(host, quota, &mut |view, session| {
                let mut stop=self.controller.should_pause(view)?;
                if view.visible {
                    let procedure=session.program().program().procedures.get(view.procedure.0 as usize).map(|p|p.name.as_str());
                    for watch in &mut self.watches {
                        if self.watch_budget_exhausted || matches!(watch.kind,WatchKind::Expression) || watch.module.is_some_and(|id|id!=view.span.source())
                            || watch.procedure.as_ref().is_some_and(|name| procedure.is_none_or(|p| !p.eq_ignore_ascii_case(name))) { continue; }
                        self.watch_evaluations=self.watch_evaluations.saturating_add(1);
                        if self.watch_evaluations>100_000 {
                            self.watch_budget_exhausted=true;
                            self.diagnostics.push(error("Conditional watches disabled after their evaluation budget; reset to re-enable them."));
                            stop=true;break;
                        }
                        let result=evaluate::evaluate(&watch.expression,&|name|session.read_checkpoint_local(view,name)).and_then(|value| {
                            if value.payload_bytes()>65_536 {Err(error("watch payload limit; inspect a specific element"))} else {Ok(value)}
                        });
                        if let Ok(value)=&result {
                            let compared=if matches!(watch.kind,WatchKind::BreakWhenTrue) {
                                match vba_runtime::condition(value) {Ok(value)=>Value::Boolean(value),Err(e)=>{watch.result=Err(format!("{e:?}"));continue;}}
                            } else { value.clone() };
                            let previous=watch.previous.as_ref().filter(|(frame,_)|*frame==view.frame).map(|(_,value)|value);
                            stop |= match watch.kind { WatchKind::Expression=>false, WatchKind::BreakWhenChanged=>previous.is_some_and(|old|old!=&compared), WatchKind::BreakWhenTrue=>compared==Value::Boolean(true) && previous!=Some(&Value::Boolean(true)) };
                            watch.previous=Some((view.frame,compared));
                        }
                        watch.result=result.map_err(|d|d.message);
                    }
                }
                Ok(stop)
            })?
        };
        let finished_host_call = self.finish_host_call(host)?;
        if !finished_host_call && let Outcome::Failed(failure) = &outcome {
            let mut d = Diagnostic::new(
                "VBA_EXECUTION",
                format!(
                    "{}{}",
                    failure
                        .number
                        .map_or(String::new(), |n| format!("Error {n}: ")),
                    failure.message
                ),
            );
            if let Some(span) = failure.frames.first().and_then(|f| f.span) {
                d = d.at(span);
            }
            self.diagnostics = vec![d.clone()];
            self.navigate_diagnostic(&d);
        }
        if matches!(outcome, Outcome::Paused(_)) {
            self.selected_frame = 0;
            if let Some(statement) = self.temporary_breakpoint.take() {
                self.controller.remove_breakpoint(statement);
            }
            self.show_execution();
        }
        if !finished_host_call
            && let Some(session) = &mut self.session
            && session.has_suspended_invocation()
            && matches!(
                session.outcome(),
                Outcome::Completed(_) | Outcome::Failed(_) | Outcome::Cancelled
            )
        {
            session.finish_suspended_callback(host)?;
        }
        self.refresh_watches();
        Ok(())
    }
    pub fn pause(&self) -> Option<&Pause> {
        match self.session.as_ref().map(Session::outcome) {
            Some(Outcome::Paused(p)) => Some(p),
            _ => None,
        }
    }
    pub fn frame_description(&self, index: usize) -> String {
        let Some(session) = &self.session else {
            return "Not in break mode".into();
        };
        let Some(frame) = self.pause().and_then(|p| p.frames.get(index)) else {
            return "Unavailable frame".into();
        };
        let Some(procedure) = session
            .program()
            .program()
            .procedures
            .get(frame.procedure.0 as usize)
        else {
            return "Unavailable procedure".into();
        };
        let Some(source) = session
            .program()
            .program()
            .sources
            .get(procedure.source.0 as usize)
        else {
            return procedure.name.clone();
        };
        let line = frame.span.map_or(0, |span| {
            let projection = CodeProjection::new(source.file.text());
            line_starts(&projection.text)
                .take_while(|start| *start <= projection.to_view(span.start() as usize))
                .count()
                .max(1)
        });
        format!("{}  {}:{line}", procedure.name, source.file.name())
    }
    pub fn frames(&self) -> Vec<FrameSnapshot> {
        self.pause().map_or(vec![], |p| p.frames.clone())
    }
    pub fn handle(&self) -> Result<Handle> {
        if self.stale {
            return Err(error("inspection unavailable: source changed"));
        }
        let pause = self.pause().ok_or_else(|| error("not in break mode"))?;
        let frame = pause
            .frames
            .get(self.selected_frame)
            .ok_or_else(|| error("unknown stack frame"))?;
        Ok(Handle {
            frame: frame.id,
            ..pause.handle
        })
    }
    pub fn locals(&self) -> Vec<(String, ScalarKind, Value)> {
        let Ok(handle) = self.handle() else {
            return vec![];
        };
        let Some(session) = &self.session else {
            return vec![];
        };
        self.pause()
            .and_then(|p| p.frames.get(self.selected_frame))
            .map_or(vec![], |f| {
                f.locals
                    .iter()
                    .filter_map(|l| {
                        session
                            .read_local(handle, &l.name)
                            .ok()
                            .map(|v| (l.name.clone(), l.kind, v))
                    })
                    .collect()
            })
    }
    pub fn evaluate(&self, expression: &str) -> Result<Value> {
        let handle = self.handle()?;
        let session = self.session.as_ref().ok_or_else(|| error("no session"))?;
        evaluate::evaluate(expression, &|name| session.read_local(handle, name))
    }
    pub fn edit_local(&mut self, name: &str, expression: &str) -> Result<()> {
        let value = self.evaluate(expression)?;
        let handle = self.handle()?;
        let session = self.session.as_ref().ok_or_else(|| error("no session"))?;
        let (name, indices, value) =
            evaluate::edit_target(name, value, &|name| session.read_local(handle, name))?;
        let session = self.session.as_mut().ok_or_else(|| error("no session"))?;
        if let Some(indices) = indices {
            session.edit_array_element(handle, &name, &indices, value)?;
        } else {
            session.edit_local(handle, &name, value)?;
        }
        self.refresh_watches();
        Ok(())
    }
    pub fn immediate(&mut self, text: &str) -> Result<()> {
        let text = text.trim();
        if text.len() > 1024 {
            return Err(error("immediate expression budget exceeded"));
        }
        let expression = text
            .strip_prefix('?')
            .or_else(|| text.strip_prefix("Debug.Print "))
            .or_else(|| text.strip_prefix("Print "));
        if let Some(expression) = expression {
            let value = self.evaluate(expression.trim())?;
            self.message(display_value(&value));
            return Ok(());
        }
        if let Some((name, expression)) = text.split_once('=') {
            let name = name.trim();
            return self.edit_local(name, expression.trim());
        }
        Err(error(
            "Immediate supports ? expression and active-frame local assignment; calls and property access are unavailable",
        ))
    }
    pub fn set_break_on_errors(&mut self, enabled: bool) {
        self.break_on_errors = enabled;
        if enabled {
            self.break_in_class_modules = false;
        }
        if let Some(session) = &mut self.session {
            session.set_break_on_error(enabled);
            session.set_break_in_class_modules(self.break_in_class_modules);
        }
    }
    pub fn set_break_in_class_modules(&mut self, enabled: bool) {
        self.break_in_class_modules = enabled;
        if enabled {
            self.break_on_errors = false;
        }
        if let Some(session) = &mut self.session {
            session.set_break_on_error(self.break_on_errors);
            session.set_break_in_class_modules(enabled);
        }
    }
    pub fn add_watch(&mut self, expression: &str) -> Result<()> {
        self.add_watch_kind(expression, WatchKind::Expression, None, None)
    }
    pub fn add_watch_kind(
        &mut self,
        expression: &str,
        kind: WatchKind,
        module: Option<SourceId>,
        procedure: Option<String>,
    ) -> Result<()> {
        if expression.len() > 1024
            || expression.trim().is_empty()
            || self.watches.len() >= MAX_WATCHES
        {
            return Err(error("watch expression budget exceeded"));
        }
        self.watches.push(Watch {
            expression: expression.into(),
            result: Err("Not in break mode".into()),
            kind,
            module,
            procedure,
            previous: None,
        });
        self.refresh_watches();
        Ok(())
    }
    pub fn refresh_watches(&mut self) {
        let stop = self.execution();
        let results = self
            .watches
            .iter()
            .map(|w| {
                if self.watch_budget_exhausted && w.kind != WatchKind::Expression {
                    return Err(
                        "Conditional watch evaluation budget exhausted; reset to re-enable".into(),
                    );
                }
                if w.module
                    .is_some_and(|id| stop.as_ref().is_none_or(|s| s.source != id))
                    || w.procedure.as_ref().is_some_and(|name| {
                        stop.as_ref()
                            .is_none_or(|s| !s.procedure.eq_ignore_ascii_case(name))
                    })
                {
                    return Err("Out of scope".into());
                }
                self.evaluate(&w.expression)
                    .and_then(|value| {
                        if value.payload_bytes() > 65_536 {
                            Err(error("watch payload limit; inspect a specific element"))
                        } else if w.kind == WatchKind::BreakWhenTrue {
                            vba_runtime::condition(&value).map_err(|e| error(&format!("{e:?}")))?;
                            Ok(value)
                        } else {
                            Ok(value)
                        }
                    })
                    .map_err(|d| d.message)
            })
            .collect::<Vec<_>>();
        for (watch, result) in self.watches.iter_mut().zip(results) {
            watch.result = result;
        }
    }
    pub fn select_frame(&mut self, index: usize) -> Result<()> {
        if self.pause().is_none_or(|p| index >= p.frames.len()) {
            return Err(error("unknown stack frame"));
        }
        self.selected_frame = index;
        self.show_execution();
        self.refresh_watches();
        Ok(())
    }
    /// Non-reused execution identity for invalidating retained embedding input.
    /// Inspection never creates or resumes an execution.
    pub fn execution_identity(&self) -> Option<SessionInstance> {
        self.session.as_ref().map(Session::instance)
    }
    pub fn execution(&self) -> Option<StopLocation> {
        self.frame_location(self.selected_frame)
    }
    pub fn frame_location(&self, index: usize) -> Option<StopLocation> {
        let session = self.session.as_ref()?;
        let pause = self.pause()?;
        let frame = pause.frames.get(index)?;
        let span = frame
            .span
            .or_else(|| pause.checkpoint.as_ref().map(|c| c.span))?;
        let source = session
            .program()
            .program()
            .sources
            .iter()
            .find(|s| s.file.id() == span.source())?;
        Some(StopLocation {
            source: span.source(),
            span,
            line: source.file.position(span).ok()?.0,
            procedure: session
                .program()
                .program()
                .procedures
                .get(frame.procedure.0 as usize)?
                .name
                .clone(),
        })
    }
    pub fn show_execution(&mut self) {
        if let Some(stop) = self.execution()
            && let Some(index) = self.modules.iter().position(|m| m.id == stop.source)
        {
            self.active = index;
            if let Some(m) = self.active_module_mut() {
                m.caret = stop.span.start() as usize;
            }
        }
    }
    pub fn navigate_diagnostic(&mut self, diagnostic: &Diagnostic) {
        if let Some(span) = diagnostic.span
            && let Some(index) = self.modules.iter().position(|m| m.id == span.source())
        {
            self.active = index;
            if let Some(m) = self.active_module_mut() {
                m.caret = span.start() as usize;
            }
        }
    }
    pub fn output(&self) -> Vec<String> {
        self.session.as_ref().map_or(vec![], |s| {
            s.output()
                .iter()
                .take(256)
                .map(|v| String::from_utf16_lossy(v.units()))
                .collect()
        })
    }
    fn statements(&mut self, byte: usize) -> Result<Vec<(StatementId, Span)>> {
        let module = self
            .active_module()
            .ok_or_else(|| error("no active module"))?;
        let id = module.id;
        let line = module.line_at(byte);
        let program = if let Some(s) = &self.session {
            s.program().clone()
        } else {
            self.compile()?
        };
        let source = program
            .program()
            .sources
            .iter()
            .find(|s| s.file.id() == id)
            .ok_or_else(|| error("module not in compiled project"))?;
        let mut found = program
            .program()
            .procedures
            .iter()
            .flat_map(|p| &p.checkpoints)
            .filter(|c| {
                c.visible
                    && c.span.source() == id
                    && source.file.position(c.span).is_ok_and(|(l, _)| l == line)
            })
            .map(|c| (c.statement, c.span))
            .collect::<Vec<_>>();
        found.sort_by_key(|(_, s)| s.start());
        found.dedup_by_key(|(id, _)| id.ordinal);
        if found.is_empty() {
            return Err(error(
                "This line has no executable statement; breakpoint was not relocated.",
            ));
        }
        Ok(found)
    }
    pub fn toggle_breakpoint_at(&mut self, byte: usize) -> Result<()> {
        if self.stale {
            return Err(error("reset before editing breakpoints on changed source"));
        }
        let statements = self.statements(byte)?;
        let (statement, span) = statements
            .iter()
            .rev()
            .find(|(_, s)| s.start() as usize <= byte)
            .or_else(|| statements.first())
            .copied()
            .ok_or_else(|| error("no statement"))?;
        let module = self.active_module_mut().ok_or_else(|| error("no module"))?;
        let inserted = if module.breakpoints.remove(&span.start()) {
            false
        } else {
            module.breakpoints.insert(span.start());
            true
        };
        if let Some(session) = &self.session {
            if inserted {
                self.controller.set_breakpoint(
                    session,
                    &session.program().program().revision,
                    statement,
                )?;
            } else {
                self.controller.remove_breakpoint(statement);
            }
        }
        Ok(())
    }
    pub fn run_to_cursor(&mut self, host: &mut impl Host) -> Result<()> {
        if self.mode() != Mode::Break {
            return Err(error("Run to Cursor currently requires break mode"));
        }
        let byte = self.active_module().map_or(0, |m| m.caret);
        let statement = self
            .statements(byte)?
            .first()
            .map(|(id, _)| *id)
            .ok_or_else(|| error("no statement"))?;
        let s = self.session.as_mut().ok_or_else(|| error("no session"))?;
        self.controller
            .set_breakpoint(s, &s.program().program().revision, statement)?;
        let permanent = self.modules.iter().any(|m| {
            m.id == statement.source
                && m.breakpoints.iter().any(|b| {
                    s.program()
                        .program()
                        .procedures
                        .iter()
                        .flat_map(|p| &p.checkpoints)
                        .any(|c| c.statement == statement && c.span.start() == *b)
                })
        });
        self.temporary_breakpoint = if permanent { None } else { Some(statement) };
        self.dispatch(Action::Run, host)
    }
    pub fn set_next_statement(&mut self) -> Result<()> {
        let handle = self.handle()?;
        let byte = self
            .active_module()
            .ok_or_else(|| error("no active module"))?
            .caret;
        let target = self
            .statements(byte)?
            .first()
            .map(|(id, _)| *id)
            .ok_or_else(|| error("no executable target"))?;
        self.session
            .as_mut()
            .ok_or_else(|| error("no session"))?
            .set_next_statement(handle, target)?;
        self.selected_frame = 0;
        self.show_execution();
        self.refresh_watches();
        Ok(())
    }
    pub fn find(&mut self, query: &str, from: usize) -> Option<(usize, usize)> {
        let module = self.active_module_mut()?;
        if query.is_empty() {
            return None;
        }
        let projection = CodeProjection::new(&module.text);
        let start = projection.to_view(from);
        let byte = projection
            .text
            .get(start..)?
            .find(query)
            .map(|n| n + start)
            .or_else(|| projection.text.get(..start)?.find(query))?;
        let raw = projection.to_source(byte);
        module.caret = raw;
        Some((raw, projection.to_source(byte + query.len())))
    }
    pub fn replace_all(&mut self, query: &str, replacement: &str) -> Result<usize> {
        self.replace_with(
            query,
            replacement,
            FindOptions {
                match_case: true,
                ..Default::default()
            },
        )
    }
    pub fn completions(&self, prefix: &str) -> Vec<String> {
        let mut names = BTreeSet::new();
        if prefix.contains('.') {
            if let Some((owner, member)) = prefix.rsplit_once('.') {
                let receiver_type = self.receiver_expression_type(owner);
                let vba_shadowed = self
                    .source_completions()
                    .iter()
                    .any(|(name, _)| name.eq_ignore_ascii_case("VBA"));
                if owner.eq_ignore_ascii_case("VBA") && !vba_shadowed {
                    for descriptor in vba_values::INTRINSIC_DESCRIPTORS {
                        if descriptor
                            .spelling
                            .to_ascii_lowercase()
                            .starts_with(&member.to_ascii_lowercase())
                        {
                            names.insert(descriptor.spelling.to_owned());
                        }
                    }
                }
                if owner.eq_ignore_ascii_case("Debug")
                    && "print".starts_with(&member.to_ascii_lowercase())
                {
                    names.insert("Print".into());
                }
                for item in &self.catalog {
                    if self.catalog_owner_matches(item, receiver_type.as_deref().unwrap_or(owner))
                        && item.supported
                        && item
                            .name
                            .to_ascii_lowercase()
                            .starts_with(&member.to_ascii_lowercase())
                    {
                        names.insert(item.name.clone());
                    }
                }
            }
        } else {
            for (name, _) in self.source_completions() {
                if name
                    .to_ascii_lowercase()
                    .starts_with(&prefix.to_ascii_lowercase())
                {
                    names.insert(name);
                }
            }
            for descriptor in vba_values::INTRINSIC_DESCRIPTORS {
                if descriptor
                    .spelling
                    .to_ascii_lowercase()
                    .starts_with(&prefix.to_ascii_lowercase())
                {
                    names.insert(descriptor.spelling.to_owned());
                }
                for alias in descriptor.aliases {
                    if alias
                        .to_ascii_lowercase()
                        .starts_with(&prefix.to_ascii_lowercase())
                    {
                        names.insert((*alias).to_owned());
                    }
                }
            }
            for (name, _, _) in self.locals() {
                if name
                    .to_ascii_lowercase()
                    .starts_with(&prefix.to_ascii_lowercase())
                {
                    names.insert(name);
                }
            }
            for word in [
                "Sub",
                "Function",
                "End",
                "Dim",
                "As",
                "Long",
                "String",
                "Byte",
                "Integer",
                "Single",
                "Double",
                "Currency",
                "Date",
                "Variant",
                "Object",
                "Static",
                "Public",
                "Private",
                "Const",
                "Empty",
                "Null",
                "Nothing",
                "True",
                "False",
                "Boolean",
                "If",
                "Then",
                "Else",
                "For",
                "To",
                "Next",
                "ByVal",
                "ByRef",
                "Option",
                "Explicit",
                "Debug.Print",
            ] {
                if word
                    .to_ascii_lowercase()
                    .starts_with(&prefix.to_ascii_lowercase())
                {
                    names.insert(word.into());
                }
            }
        }
        names.into_iter().take(128).collect()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SyntaxClass {
    Text,
    Keyword,
    String,
    Comment,
    Number,
}
/// Highlight source through the same bounded lexer used by compilation.
pub fn syntax_spans(text: &str) -> Vec<(std::ops::Range<usize>, SyntaxClass)> {
    let Ok(file) = SourceFile::new(SourceId(0), "editor.bas".into(), text.into()) else {
        return vec![];
    };
    vba_syntax::lex(&file)
        .tokens
        .into_iter()
        .filter(|t| t.span.start() != t.span.end())
        .map(|token| {
            let word = token.text(&file).unwrap_or_default().to_ascii_lowercase();
            let class = match token.kind {
                vba_syntax::TokenKind::Comment => SyntaxClass::Comment,
                vba_syntax::TokenKind::String => SyntaxClass::String,
                vba_syntax::TokenKind::Number => SyntaxClass::Number,
                vba_syntax::TokenKind::Word
                    if matches!(
                        word.as_str(),
                        "sub"
                            | "function"
                            | "end"
                            | "dim"
                            | "as"
                            | "long"
                            | "integer"
                            | "string"
                            | "boolean"
                            | "double"
                            | "variant"
                            | "object"
                            | "if"
                            | "then"
                            | "else"
                            | "elseif"
                            | "for"
                            | "to"
                            | "next"
                            | "byval"
                            | "byref"
                            | "option"
                            | "explicit"
                            | "public"
                            | "private"
                            | "set"
                            | "let"
                            | "on"
                            | "error"
                            | "resume"
                            | "exit"
                            | "true"
                            | "false"
                            | "nothing"
                            | "null"
                            | "empty"
                            | "static"
                            | "const"
                    ) =>
                {
                    SyntaxClass::Keyword
                }
                _ => SyntaxClass::Text,
            };
            (
                token.span.start() as usize..token.span.end() as usize,
                class,
            )
        })
        .collect()
}

#[cfg(test)]
mod watch_budget_tests {
    use super::*;
    #[test]
    fn exhausted_watch_budget_pauses_once_and_continues_with_visible_disabled_status() -> Result<()>
    {
        let mut ide = Ide::new();
        ide.add_module("Test.bas", "Sub Main()\nDebug.Print 1\nEnd Sub\n")?;
        ide.add_watch_kind("False", WatchKind::BreakWhenTrue, None, None)?;
        ide.dispatch(Action::Run, &mut NoHost)?;
        ide.watch_evaluations = 100_000;
        ide.tick(&mut NoHost)?;
        assert_eq!(ide.mode(), Mode::Break);
        assert!(
            ide.diagnostics
                .iter()
                .any(|d| d.message.contains("disabled"))
        );
        assert!(ide.watches.first().is_some_and(|w| {
            w.result
                .as_ref()
                .is_err_and(|message| message.contains("budget"))
        }));
        ide.dispatch(Action::Run, &mut NoHost)?;
        for _ in 0..10 {
            ide.tick(&mut NoHost)?;
            if ide.mode() == Mode::Completed {
                break;
            }
        }
        assert_eq!(ide.mode(), Mode::Completed);
        assert_eq!(ide.output(), vec!["1"]);
        Ok(())
    }
}

#[cfg(test)]
mod document_module_tests {
    use super::*;

    #[test]
    fn document_code_name_is_validated_and_import_stays_inert() -> Result<()> {
        let mut ide = Ide::new();
        let source = "Attribute VB_Name = \"SheetCode\"\nPrivate Sub Worksheet_Change(ByVal Target As Range)\nDebug.Print 1\nEnd Sub";
        let id = ide.add_document_module("Sheet1.cls", "SheetCode", source)?;
        let module = ide
            .modules
            .iter()
            .find(|module| module.id == id)
            .ok_or_else(|| error("module missing"))?;
        assert_eq!(module.name, "Sheet1.cls");
        assert_eq!(module.code_name.as_deref(), Some("SheetCode"));
        assert_eq!(ide.output(), Vec::<String>::new());
        assert!(
            ide.add_document_module("Sheet2.cls", "OtherName", source)
                .is_err()
        );
        assert!(
            ide.add_document_module("Sheet2.cls", "1Bad", source)
                .is_err()
        );
        Ok(())
    }
}

#[cfg(test)]
mod form_support_tests {
    use super::*;
    use crate::forms::{Bounds, ControlKind, DesignEdit};

    fn classes(ide: &Ide) -> Result<Vec<String>> {
        Ok(ide
            .form_modules()?
            .iter()
            .map(|m| m.module.source.name().to_owned())
            .filter(|name| name.starts_with("VbaForm"))
            .collect())
    }

    #[test]
    fn support_classes_follow_the_kinds_a_project_can_create() -> Result<()> {
        let mut ide = Ide::new();
        let id = ide.add_form("Plain")?;
        ide.edit_form(
            id,
            DesignEdit::Add(
                ControlKind::Label,
                Bounds {
                    left: 12.0,
                    top: 12.0,
                    width: 120.0,
                    height: 24.0,
                },
            ),
        )?;
        let pruned = classes(&ide)?;
        for kept in ["VbaFormLabel.cls", "VbaFormPage.cls", "VbaFormControls.cls"] {
            assert!(
                pruned.iter().any(|n| n == kept),
                "{kept} missing: {pruned:?}"
            );
        }
        for gone in [
            "VbaFormCheckBox.cls",
            "VbaFormMultiPage.cls",
            "VbaFormRefEdit.cls",
        ] {
            assert!(!pruned.iter().any(|n| n == gone), "{gone} kept: {pruned:?}");
        }
        // Code that may call Controls.Add keeps every kind.
        ide.add_module(
            "Main.bas",
            "Sub Main()\nDim c As Object\nSet c=Plain.Controls\nc.Add \"Forms.CheckBox.1\"\nEnd Sub",
        )?;
        let all = classes(&ide)?;
        for kind in crate::form_project::SUPPORT_KINDS {
            let name = format!("{}.cls", crate::form_project::class_name(kind));
            assert!(all.contains(&name), "{name} missing: {all:?}");
        }
        assert!(all.len() > pruned.len());
        Ok(())
    }
}
