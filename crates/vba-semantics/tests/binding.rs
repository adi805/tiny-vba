use std::error::Error;
use vba_diagnostics::{SourceFile, SourceId};
use vba_semantics::{Expr, ExprKind, Statement, StatementKind, bind};
use vba_syntax::{ModuleKind, parse};
use vba_values::{Intrinsic, ScalarKind, Value};
fn parsed(text: &str) -> Result<vba_syntax::ParseResult, Box<dyn Error>> {
    Ok(parse(
        &SourceFile::new(SourceId(8), "binding.bas".into(), text.into())?,
        ModuleKind::Standard,
    )?)
}
#[test]
fn parameters_result_user_and_implicit_locals_have_stable_layout() -> Result<(), Box<dyn Error>> {
    let p = bind(
        &[parsed(
            "Function Answer(ByVal seed As Long) As Long\nDim X As Integer\nx=1\nimplicit=seed\nAnswer=implicit\nEnd Function",
        )?],
        "aNsWeR",
    )?;
    let proc = p.procedures.first().ok_or("procedure")?;
    let layout: Vec<_> = proc
        .locals
        .iter()
        .map(|l| (l.name.as_str(), l.kind, l.parameter, l.result))
        .collect();
    assert_eq!(
        layout,
        [
            ("seed", ScalarKind::Long, true, false),
            ("Answer", ScalarKind::Long, false, true),
            ("X", ScalarKind::Integer, false, false),
            ("implicit", ScalarKind::Variant, false, false)
        ]
    );
    Ok(())
}
#[test]
fn constants_are_typed_and_never_writable_and_explicit_errors_have_exact_span()
-> Result<(), Box<dyn Error>> {
    let p = bind(
        &[parsed(
            "Const Seed=7\nFunction Answer() As Long\nAnswer=seed\nEnd Function",
        )?],
        "Answer",
    )?;
    let statement = p
        .procedures
        .first()
        .and_then(|p| p.body.first())
        .ok_or("assignment")?;
    assert!(
        matches!(&statement.kind,StatementKind::Assign {value,..} if matches!(value.kind,ExprKind::Constant(Value::Integer(7))))
    );
    assert!(
        bind(
            &[parsed("Const Seed=7\nSub Answer()\nseed=8\nEnd Sub")?],
            "Answer"
        )
        .is_err()
    );
    let parsed = parsed("Option Explicit\nSub Answer()\nunknown=1\nEnd Sub")?;
    let error = bind(std::slice::from_ref(&parsed), "Answer")
        .err()
        .ok_or("reject")?;
    let span = error.span.ok_or("span")?;
    assert_eq!(parsed.module.source.slice(span)?, "unknown");
    assert_eq!(parsed.module.source.position(span)?, (3, 1));
    Ok(())
}
#[test]
fn binding_bounds_constant_expansion_slots_and_procedure_counts() -> Result<(), Box<dyn Error>> {
    let text = format!(
        "Const Large=\"{}\"\nFunction Answer() As String\n{}End Function",
        "a".repeat(20_000),
        "Answer=Large\n".repeat(2000)
    );
    let error = bind(&[parsed(&text)?], "Answer")
        .err()
        .ok_or("expansion must be bounded")?;
    assert_eq!(error.code, "VBA0111");
    let mut text = "Sub Answer()\n".to_owned();
    for i in 0..4097 {
        text.push_str(&format!("Dim v{i}\n"));
    }
    text.push_str("End Sub");
    assert_eq!(
        bind(&[parsed(&text)?], "Answer").err().ok_or("slots")?.code,
        "VBA0111"
    );
    let mut text = "Sub Answer()\nEnd Sub\n".to_owned();
    for i in 0..4096 {
        text.push_str(&format!("Sub P{i}()\nEnd Sub\n"));
    }
    assert_eq!(
        bind(&[parsed(&text)?], "Answer")
            .err()
            .ok_or("procedures")?
            .code,
        "VBA0111"
    );
    Ok(())
}
#[test]
fn invalid_syntax_and_byref_launch_are_rejected_before_lowering() -> Result<(), Box<dyn Error>> {
    assert!(bind(&[parsed("Sub Answer()\nx=)\nEnd Sub")?], "Answer").is_err());
    let error = bind(&[parsed("Sub Answer(ByRef x As Long)\nEnd Sub")?], "Answer")
        .err()
        .ok_or("launch")?;
    assert!(error.message.contains("entry parameters"));
    assert!(
        bind(
            &[parsed("Sub Answer()\nDim x As UnknownType\nEnd Sub")?],
            "Answer"
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn with_blocks_bind_a_hidden_object_slot_and_innermost_leading_dots() -> Result<(), Box<dyn Error>>
{
    let p = bind(
        &[parsed(
            "Function Answer() As Long\nDim w As Object\nSet w=Nothing\nWith w\n.Value=1\nWith w\n.Value=2\nEnd With\nEnd With\nEnd Function",
        )?],
        "Answer",
    )?;
    let proc = p.procedures.first().ok_or("procedure")?;
    let slots: Vec<_> = proc
        .locals
        .iter()
        .enumerate()
        .filter(|(_, l)| l.synthetic)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(slots.len(), 2, "one hidden With slot per With block");
    let mut depth = 0usize;
    let mut innermost = None;
    for statement in &proc.body {
        if let StatementKind::Assign {
            slot, object: true, ..
        } = &statement.kind
            && slots.contains(slot)
        {
            depth += 1;
            innermost = Some(*slot);
        }
    }
    assert_eq!(depth, 2);
    // Leading-dot members inside the inner block resolve to the innermost slot.
    let uses: Vec<_> = collect_foreign_targets(&proc.body);
    assert!(uses.contains(&innermost.ok_or("inner slot")?));
    Ok(())
}
fn collect_foreign_targets(body: &[Statement]) -> Vec<usize> {
    let mut out = Vec::new();
    for statement in body {
        match &statement.kind {
            StatementKind::Foreign(expr) | StatementKind::Assign { value: expr, .. } => {
                collect_expr_targets(expr, &mut out);
            }
            StatementKind::If {
                arms, otherwise, ..
            } => {
                for arm in arms {
                    collect_expr_targets(&arm.condition, &mut out);
                    out.extend(collect_foreign_targets(&arm.body));
                }
                out.extend(collect_foreign_targets(otherwise));
            }
            _ => (),
        }
    }
    out
}
fn collect_expr_targets(expr: &Expr, out: &mut Vec<usize>) {
    if let ExprKind::Foreign { target, .. } = &expr.kind
        && let ExprKind::Local(slot) = &target.kind
    {
        out.push(*slot);
    }
}

#[test]
fn leading_dots_outside_a_with_block_are_refused() -> Result<(), Box<dyn Error>> {
    let source = parsed("Sub Demo()\n.Value=1\nEnd Sub")?;
    assert!(bind(&[source], "Demo").is_err());
    Ok(())
}

#[test]
fn project_declarations_shadow_host_globals() -> Result<(), Box<dyn Error>> {
    let import = vba_foreign::Import {
        name: "Helper".into(),
        root: "Workbook".into(),
        member: Some("Helper".into()),
        kind: vba_foreign::InvokeKind::Get,
    };
    let p = vba_semantics::bind_with_imports(
        &[parsed(
            "Function Answer() As Long\nAnswer=Helper\nEnd Function\nFunction Helper() As Long\nHelper=42\nEnd Function",
        )?],
        "Answer",
        &[import],
    )?;
    let proc = p
        .procedures
        .iter()
        .find(|p| p.signature.name == "Answer")
        .ok_or("Answer")?;
    // `Helper` resolves to the project Function call, not the host import.
    assert!(matches!(
        proc.body.first().ok_or("assign")?.kind,
        StatementKind::Assign { .. }
    ));
    assert!(!format!("{:?}", proc.body.first().ok_or("assign")?.kind).contains("Foreign"));
    Ok(())
}

#[test]
fn document_implicit_me_members_precede_host_globals() -> Result<(), Box<dyn Error>> {
    let import = vba_foreign::Import {
        name: "Range".into(),
        root: "Excel".into(),
        member: Some("Range".into()),
        kind: vba_foreign::InvokeKind::Call,
    };
    let fallback = import.clone();
    let source = parse(
        &SourceFile::new(
            SourceId(9),
            "Sheet.cls".into(),
            "Attribute VB_Name = \"SheetCode\"\nSub Changed()\nRange(\"A1\").Value=5\nEnd Sub"
                .into(),
        )?,
        ModuleKind::Document,
    )?;
    let main = parse(
        &SourceFile::new(
            SourceId(10),
            "Main.bas".into(),
            "Sub Main()\nEnd Sub".into(),
        )?,
        ModuleKind::Standard,
    )?;
    let mut members = std::collections::BTreeMap::new();
    members.insert("sheetcode".to_string(), vec!["Range".to_string()]);
    let p = vba_semantics::bind_with_references(
        &[source, main],
        "Main",
        &[import],
        &vba_foreign::ReferenceSet::default(),
        &members,
    )?;
    let proc = p.procedures.first().ok_or("procedure")?;
    let StatementKind::Foreign(expr) = &proc.body.first().ok_or("statement")?.kind else {
        return Err("member statement".into());
    };
    let ExprKind::Foreign { target, member, .. } = &expr.kind else {
        return Err("foreign".into());
    };
    assert_eq!(member, "Value");
    let ExprKind::Foreign { target, member, .. } = &target.kind else {
        return Err("range dispatch".into());
    };
    assert_eq!(member, "Range");
    let ExprKind::Local(slot) = &target.kind else {
        return Err("receiver".into());
    };
    let receiver = proc.locals.get(*slot).ok_or("local")?;
    assert!(receiver.receiver, "bare Range dispatches on Me");
    // A member applied to an implicit member keeps the write: `Content.Text = x`
    // binds `Content` as `Me.Content` and applies the Let on the result.
    let source = parse(
        &SourceFile::new(
            SourceId(11),
            "Doc.cls".into(),
            "Attribute VB_Name = \"ThisDocument\"\nSub Changed()\nContent.Text=\"x\"\nEnd Sub"
                .into(),
        )?,
        ModuleKind::Document,
    )?;
    let main = parse(
        &SourceFile::new(
            SourceId(12),
            "Main.bas".into(),
            "Sub Main()\nEnd Sub".into(),
        )?,
        ModuleKind::Standard,
    )?;
    let mut content_members = std::collections::BTreeMap::new();
    content_members.insert("thisdocument".to_string(), vec!["Content".to_string()]);
    let p = vba_semantics::bind_with_references(
        &[source, main],
        "Main",
        &[],
        &vba_foreign::ReferenceSet::default(),
        &content_members,
    )?;
    let proc = p
        .procedures
        .iter()
        .find(|p| p.signature.name == "Changed")
        .ok_or("Changed")?;
    let StatementKind::Foreign(expr) = &proc.body.first().ok_or("statement")?.kind else {
        return Err("member statement".into());
    };
    let ExprKind::Foreign { member, .. } = &expr.kind else {
        return Err("outer member".into());
    };
    assert_eq!(
        member, "Text",
        "the member write is retained on the implicit receiver"
    );
    // Without the declaration the same name falls back to the host import.
    let p = vba_semantics::bind_with_references(
        &[
            parse(
                &SourceFile::new(
                    SourceId(9),
                    "Sheet.cls".into(),
                    "Attribute VB_Name = \"SheetCode\"\nSub Changed()\nRange(\"A1\").Value=5\nEnd Sub".into(),
                )?,
                ModuleKind::Document,
            )?,
            parse(
                &SourceFile::new(SourceId(10), "Main.bas".into(), "Sub Main()\nEnd Sub".into())?,
                ModuleKind::Standard,
            )?,
        ],
        "Main",
        &[fallback],
        &vba_foreign::ReferenceSet::default(),
        &std::collections::BTreeMap::new(),
    )?;
    let proc = p.procedures.first().ok_or("procedure")?;
    let StatementKind::Foreign(expr) = &proc.body.first().ok_or("statement")?.kind else {
        return Err("member statement".into());
    };
    let ExprKind::Foreign { target, .. } = &expr.kind else {
        return Err("foreign".into());
    };
    let ExprKind::Foreign { target, .. } = &target.kind else {
        return Err("range dispatch".into());
    };
    let ExprKind::Local(slot) = &target.kind else {
        return Err("receiver".into());
    };
    let receiver = proc.locals.get(*slot).ok_or("local")?;
    assert!(
        receiver.host_root,
        "without declaration Range is the host global"
    );
    Ok(())
}

#[test]
fn msgbox_and_doevents_bind_as_call_statements_after_project_declarations()
-> Result<(), Box<dyn Error>> {
    let p = bind(
        &[parsed(
            "Sub Main()\nMsgBox \"Done\", 64\nCall MsgBox(\"Again\")\nDoEvents\nEnd Sub",
        )?],
        "Main",
    )?;
    let proc = p.procedures.first().ok_or("Main")?;
    let functions = proc
        .body
        .iter()
        .map(|s| match &s.kind {
            StatementKind::Foreign(Expr {
                kind: ExprKind::Intrinsic { function, .. },
                ..
            }) => Some(*function),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        functions,
        [
            Some(Intrinsic::MsgBox),
            Some(Intrinsic::MsgBox),
            Some(Intrinsic::DoEvents)
        ]
    );
    // A project procedure of the same name is called instead.
    let p = bind(
        &[parsed(
            "Sub Main()\nMsgBox \"Done\"\nEnd Sub\nSub MsgBox(ByVal text As String)\nEnd Sub",
        )?],
        "Main",
    )?;
    let main = p
        .procedures
        .iter()
        .find(|p| p.signature.name == "Main")
        .ok_or("Main")?;
    assert!(matches!(
        main.body.first().ok_or("call")?.kind,
        StatementKind::Call { .. }
    ));
    // Other library functions and unknown names stay unknown procedures.
    for statement in [
        "Left \"abc\", 1",
        "Now",
        "Input$ 1, 2",
        "InputBox \"Name?\"",
        "Shell \"x\"",
        "Undefined 1",
    ] {
        let error = bind(
            &[parsed(&format!("Sub Main()\n{statement}\nEnd Sub"))?],
            "Main",
        )
        .err()
        .ok_or(statement)?;
        assert_eq!(error.code, "VBA0110", "{statement}");
    }
    // Argument counts are checked as for the function form.
    let error = bind(&[parsed("Sub Main()\nMsgBox\nEnd Sub")?], "Main")
        .err()
        .ok_or("MsgBox without a prompt")?;
    assert_eq!(error.message, "intrinsic argument count");
    Ok(())
}

#[test]
fn select_case_in_form_source_parses_and_binds() -> Result<(), Box<dyn Error>> {
    let src = parse(
        &SourceFile::new(
            SourceId(9),
            "frmAksi.frm".into(),
            "Sub Aksi(code As Long)\nSelect Case code\nCase 1: code = 2\nCase 2, 3\ncode = 4\nCase Else\ncode = 0\nEnd Select\nEnd Sub"
                .into(),
        )?,
        ModuleKind::Class,
    )?;
    assert!(src.syntax_valid(), "{:?}", src.diagnostics);
    // bind() resolves the entry against Standard modules only; the form class
    // module rides along so the desugared Select Case can be asserted post-bind.
    let host = parse(
        &SourceFile::new(
            SourceId(11),
            "Host.bas".into(),
            "Sub Main()\nEnd Sub".into(),
        )?,
        ModuleKind::Standard,
    )?;
    let bound = bind(&[host, src], "Main")?;
    let proc = bound
        .procedures
        .iter()
        .find(|p| p.signature.name.eq_ignore_ascii_case("Aksi"))
        .ok_or("procedure")?;
    let StatementKind::If { arms, .. } = &proc.body.first().ok_or("Select")?.kind else {
        return Err("desugared If".into());
    };
    assert_eq!(arms.len(), 2);
    let arm = arms.first().ok_or("arm")?;
    assert!(matches!(
        &arm.condition.kind,
        ExprKind::Binary { op, .. } if op == "="
    ));
    Ok(())
}

#[test]
fn do_loop_and_longptr_declare_bind() -> Result<(), Box<dyn Error>> {
    let src = parse(
        &SourceFile::new(
            SourceId(10),
            "modRouter.bas".into(),
            "#If VBA7 Then\nPrivate Declare PtrSafe Function FindWindow Lib \"user32\" Alias \"FindWindowA\" (ByVal cls As String, ByVal title As String) As LongPtr\n#End If\nSub Router()\nDim h As LongPtr\nDim total As Long\nDo While (total Mod 64) <> 56\ntotal = total + 1\nLoop\nh = 0\nIf h = 0 Then Exit Sub\nEnd Sub"
                .into(),
        )?,
        ModuleKind::Standard,
    )?;
    assert!(src.syntax_valid(), "{:?}", src.diagnostics);
    let bound = bind(&[src], "rOuTeR")?;
    // External declares occupy procedure slots too; target Router by name.
    let proc = bound
        .procedures
        .iter()
        .find(|p| p.signature.name.eq_ignore_ascii_case("Router"))
        .ok_or("procedure")?;
    assert_eq!(proc.locals.len(), 2);
    let local = proc.locals.first().ok_or("local")?;
    assert_eq!(local.kind, ScalarKind::Long);
    let do_stmt = proc
        .body
        .iter()
        .find_map(|s| match &s.kind {
            StatementKind::Do { kind, .. } => Some(kind),
            _ => None,
        })
        .ok_or("Do")?;
    assert!(matches!(do_stmt, vba_syntax::DoKind::While));
    Ok(())
}

#[test]
fn file_io_statements_bind_to_the_host_intrinsic_family() -> Result<(), Box<dyn Error>> {
    // Task 9: `Open ... As #n`, `Close #n`, `Print #n, ...`, `Write #n, ...`, `Line Input #n, var`
    // and `MkDir path` bind as host effects, so a host without a binding fails
    // closed at runtime instead of silently dropping the write.
    let p = bind(
        &[parsed(
            "Sub Export(ByVal fPath As String)\nDim fno As Integer, baris As String\nOpen fPath For Output As #fno\nPrint #fno, baris\nWrite #fno, baris\nClose #fno\nLine Input #fno, baris\nMkDir fPath\nEnd Sub",
        )?],
        "Export",
    )?;
    let body = &p.procedures.first().ok_or("procedure")?.body;
    let mut functions = Vec::new();
    for statement in body {
        match &statement.kind {
            StatementKind::Foreign(Expr {
                kind:
                    ExprKind::Intrinsic {
                        function,
                        arguments,
                        ..
                    },
                ..
            }) => functions.push((*function, arguments.len())),
            StatementKind::Assign { value, .. } => {
                let ExprKind::Intrinsic { function, .. } = &value.kind else {
                    return Err("line input value".into());
                };
                functions.push((*function, 1));
            }
            _ => (),
        }
    }
    assert_eq!(
        functions,
        [
            (Intrinsic::FileOpen, 3),
            (Intrinsic::FilePrint, 2),
            (Intrinsic::FileWrite, 2),
            (Intrinsic::FileClose, 1),
            (Intrinsic::FileLineInput, 1),
            (Intrinsic::MkDir, 1),
        ]
    );
    Ok(())
}

#[test]
fn line_input_target_outside_the_subset_fails_closed() -> Result<(), Box<dyn Error>> {
    let error = bind(
        &[parsed(
            "Sub LoadLine(ByVal fno As Integer)\nDim ws As Object\nLine Input #fno, ws.Cells(1, 1)\nEnd Sub",
        )?],
        "LoadLine",
    );
    assert!(error.is_err());
    Ok(())
}

#[test]
fn exit_do_needs_an_enclosing_do_and_exit_for_needs_an_enclosing_for() -> Result<(), Box<dyn Error>>
{
    // `Exit Do` binds inside a bare `Do ... Loop`.
    let program = bind(
        &[parsed(
            "Sub Demo()\nDim i As Long\nDo\ni = i + 1\nIf i > 3 Then Exit Do\nLoop\nEnd Sub",
        )?],
        "Demo",
    )?;
    let procedure = program.procedures.first().ok_or("procedure")?;
    let StatementKind::Do { condition, .. } = &procedure.body.last().ok_or("Do")?.kind else {
        return Err("Do".into());
    };
    assert!(condition.is_none());

    // `Exit Do` outside any loop is rejected.
    let error = bind(&[parsed("Sub Demo()\nExit Do\nEnd Sub")?], "Demo")
        .err()
        .ok_or("reject")?;
    assert!(error.message.contains("Exit outside"), "{error}");

    // `Exit For` inside a bare `Do` without an enclosing `For` is rejected:
    // the `Do` loop does not satisfy a `For` exit.
    let error = bind(
        &[parsed("Sub Demo()\nDo\nExit For\nLoop\nEnd Sub")?],
        "Demo",
    )
    .err()
    .ok_or("reject")?;
    assert!(error.message.contains("Exit outside"), "{error}");

    // `Exit For` inside a `Do` nested in a `For` stays valid.
    bind(
        &[parsed(
            "Sub Demo()\nDim i As Long\nFor i = 1 To 3\nDo\nExit For\nLoop\nNext\nEnd Sub",
        )?],
        "Demo",
    )?;
    Ok(())
}
