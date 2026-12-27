use std::{error::Error, fs, path::Path};
use vba_diagnostics::{SourceFile, SourceId};
use vba_syntax::{DoKind, ExitKind, ExprKind, ModuleKind, StatementKind, TokenKind, lex, parse};

fn source(text: &str) -> Result<SourceFile, vba_diagnostics::Diagnostic> {
    SourceFile::new(SourceId(41), "test.bas".into(), text.into())
}
fn function(expression: &str) -> String {
    format!("Function Answer() As Long\nAnswer = {expression}\nEnd Function\n")
}

#[test]
fn qualified_declared_types_keep_exact_unicode_crlf_spans() -> Result<(), Box<dyn Error>> {
    let file = source(
        "' λ\r\nFunction Answer(ByVal item As HostLib . Mode) As HostLib.Mode\r\nDim value As HostLib.Mode\r\nEnd Function\r\n",
    )?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
    let proc = parsed.module.procedures.first().ok_or("procedure")?;
    let ty = proc
        .parameters
        .first()
        .ok_or("parameter")?
        .ty
        .as_ref()
        .ok_or("type")?;
    assert_eq!(ty.spelling, "HostLib.Mode");
    assert_eq!(file.slice(ty.span)?, "HostLib . Mode");
    assert_eq!(
        proc.result_type.as_ref().ok_or("result")?.spelling,
        "HostLib.Mode"
    );
    Ok(())
}

#[test]
fn lossless_tokens_continuations_comments_and_crlf() -> Result<(), Box<dyn Error>> {
    let text = "' café 😀\r\nOption Explicit\r\nSub Demo()\r\nRem a comment\r\nx = 1 + _\r\n 2: y = \"a\"\"b\" ' trailing\r\nEnd Sub\r\n";
    let file = source(text)?;
    let lexed = lex(&file);
    assert!(lexed.diagnostics.is_empty(), "{:?}", lexed.diagnostics);
    let rebuilt = lexed
        .tokens
        .iter()
        .map(|t| t.text(&file))
        .collect::<Result<Vec<_>, _>>()?
        .concat();
    assert_eq!(rebuilt, text);
    assert!(
        lexed
            .tokens
            .iter()
            .any(|t| t.kind == TokenKind::Continuation)
    );
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
    let procedure = parsed
        .module
        .procedures
        .first()
        .ok_or("missing procedure")?;
    let a = procedure.body.first().ok_or("missing assignment")?;
    let b = procedure.body.get(1).ok_or("missing second assignment")?;
    assert_ne!(a.site.id, b.site.id);
    assert_eq!(a.site.id.source, SourceId(41));
    assert_eq!(file.slice(a.site.span)?, "x = 1 + _\r\n 2");
    let StatementKind::Assign { value, .. } = &b.kind else {
        return Err("expected assignment".into());
    };
    assert!(matches!(&value.kind, ExprKind::String(s) if s == "a\"b"));
    Ok(())
}
#[test]
fn examples_and_twenty_scenario_bodies_parse_without_execution() -> Result<(), Box<dyn Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for relative in [
        "examples/pure-vba/Arithmetic.bas",
        "examples/foreign-host/FillCells.bas",
        "tests/syntax/m1/control.bas",
        "tests/syntax/m1/metadata.cls",
    ] {
        let file = source(&fs::read_to_string(root.join(relative))?)?;
        let kind = if relative.ends_with(".cls") {
            ModuleKind::Class
        } else {
            ModuleKind::Standard
        };
        let parsed = parse(&file, kind)?;
        assert!(
            parsed.syntax_valid(),
            "{relative}: {:?}",
            parsed.diagnostics
        );
        assert!(!parsed.module.procedures.is_empty());
    }
    let mut count = 0;
    for entry in fs::read_dir(root.join("tests/fixtures/m0"))? {
        let text = fs::read_to_string(entry?.path())?;
        let (_, body) = text.split_once("---\n").ok_or("missing body")?;
        let parsed = parse(&source(body)?, ModuleKind::Standard)?;
        assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
        count += 1;
    }
    assert_eq!(count, 20);
    Ok(())
}
#[test]
fn operator_precedence_and_parentheses_are_structural() -> Result<(), Box<dyn Error>> {
    let parsed = parse(
        &source(&function("Not 1 + 2 * 3 = -2 ^ 2 And True"))?,
        ModuleKind::Standard,
    )?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
    let statement = parsed
        .module
        .procedures
        .first()
        .and_then(|p| p.body.first())
        .ok_or("missing statement")?;
    let StatementKind::Assign { value, .. } = &statement.kind else {
        return Err("assignment".into());
    };
    let ExprKind::Binary { op, left, .. } = &value.kind else {
        return Err("And".into());
    };
    assert_eq!(op, "and");
    let ExprKind::Unary { op, value } = &left.kind else {
        return Err("Not".into());
    };
    assert_eq!(op, "not");
    let ExprKind::Binary { op, left, right } = &value.kind else {
        return Err("comparison".into());
    };
    assert_eq!(op, "=");
    assert!(
        matches!(&left.kind, ExprKind::Binary { op, right, .. } if op == "+" && matches!(&right.kind, ExprKind::Binary { op, .. } if op == "*"))
    );
    assert!(
        matches!(&right.kind, ExprKind::Unary { op, value } if op == "-" && matches!(&value.kind, ExprKind::Binary { op, .. } if op == "^"))
    );
    Ok(())
}
#[test]
fn reserved_word_argument_labels_preserve_spelling_and_spans() -> Result<(), Box<dyn Error>> {
    let file = source("Sub Demo()\nclient.Run End:=3, Type:=4\nEnd Sub\n")?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
    let StatementKind::Call { arguments, .. } = &parsed
        .module
        .procedures
        .first()
        .ok_or("procedure")?
        .body
        .first()
        .ok_or("call")?
        .kind
    else {
        return Err("call".into());
    };
    for (argument, expected) in arguments.iter().zip(["End", "Type"]) {
        let label = argument.name.as_ref().ok_or("named argument")?;
        assert_eq!(label.spelling, expected);
        assert_eq!(file.slice(label.span)?, expected);
    }
    assert_eq!(arguments.len(), 2);
    let invalid = source("Sub Demo()\nDim End As Long\nEnd Sub\n")?;
    assert!(
        !parse(&invalid, ModuleKind::Standard)?.syntax_valid(),
        "ordinary declarations still reject reserved identifiers"
    );
    Ok(())
}

#[test]
fn call_forms_named_omitted_and_parenthesized_arguments_stay_distinct() -> Result<(), Box<dyn Error>>
{
    let file = source(
        "Sub Demo()\nFoo x\nFoo (x)\nCall Foo(x)\nx = Foo(, right:=2)\nfactory(1).Run x\nEnd Sub\n",
    )?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
    let body = &parsed.module.procedures.first().ok_or("procedure")?.body;
    let StatementKind::Call {
        arguments,
        explicit,
        ..
    } = &body.first().ok_or("call")?.kind
    else {
        return Err("call".into());
    };
    assert!(!explicit);
    assert!(matches!(
        arguments
            .first()
            .and_then(|a| a.value.as_ref())
            .map(|v| &v.kind),
        Some(ExprKind::Name(_))
    ));
    let StatementKind::Call { arguments, .. } = &body.get(1).ok_or("call")?.kind else {
        return Err("call".into());
    };
    assert!(matches!(
        arguments
            .first()
            .and_then(|a| a.value.as_ref())
            .map(|v| &v.kind),
        Some(ExprKind::Parenthesized(_))
    ));
    assert!(matches!(
        &body.get(2).ok_or("call")?.kind,
        StatementKind::Call { explicit: true, .. }
    ));
    let StatementKind::Assign { value, .. } = &body.get(3).ok_or("assign")?.kind else {
        return Err("assign".into());
    };
    let ExprKind::Apply { arguments, .. } = &value.kind else {
        return Err("apply".into());
    };
    assert!(arguments.first().is_some_and(|a| a.value.is_none()));
    assert_eq!(
        arguments
            .get(1)
            .and_then(|a| a.name.as_ref())
            .map(|n| n.spelling.as_str()),
        Some("right")
    );
    Ok(())
}
#[test]
fn exact_error_span_and_bounded_recovery_preserve_following_statements()
-> Result<(), Box<dyn Error>> {
    let text = include_str!("../../../tests/syntax/m1/invalid.bas");
    let file = source(text)?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(!parsed.syntax_valid());
    assert_eq!(parsed.diagnostics.len(), 1);
    let diagnostic = parsed.diagnostics.first().ok_or("diagnostic")?;
    assert_eq!(diagnostic.code, "VBA0101");
    let span = diagnostic.span.ok_or("span")?;
    assert_eq!(file.slice(span)?, ")");
    assert_eq!(file.position(span)?, (3, 19));
    assert_eq!(
        parsed
            .module
            .procedures
            .first()
            .ok_or("recovered procedure")?
            .body
            .len(),
        2
    );
    Ok(())
}
#[test]
fn same_line_ids_and_metadata_retain_spelling_and_source_order() -> Result<(), Box<dyn Error>> {
    let file = source(
        "Attribute VB_Name = \"Demo\"\nOption Explicit\nsUb Mixed()\nx=1: y=2: z=x+y\nEnd Sub\n",
    )?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
    assert_eq!(parsed.module.attributes.len(), 1);
    let procedure = parsed.module.procedures.first().ok_or("procedure")?;
    assert_eq!(procedure.name.spelling, "Mixed");
    assert_eq!(procedure.name.key(), "mixed");
    let mut ordinals = Vec::new();
    for statement in &procedure.body {
        assert_eq!(file.position(statement.site.span)?.0, 4);
        ordinals.push(statement.site.id.ordinal);
    }
    assert_eq!(ordinals, [0, 1, 2]);
    assert_eq!(procedure.end.id.ordinal, 3);
    Ok(())
}
#[test]
fn malformed_and_unsupported_syntax_never_reports_success() -> Result<(), Box<dyn Error>> {
    for body in [
        "x =",
        "x = (1",
        "If True Then\nx=1",
        "For i = 1 To 2\nx=1",
        "Call Foo 1",
        "Foo(1, 2)",
        "Set x",
        "x=Foo(a:=)",
        "Dim x(2 To) As Long",
        "On Error Resume Missing",
        "Select Case x",
        "For Each x In y",
        "GoTo",
        "While True",
        "[escaped] = 1",
        "x = \"broken",
        "x = 1e+",
        "x = &H",
        "_\nx=1",
        "x = 1 _ ' comment",
    ] {
        let text = format!("Sub Demo()\n{body}\nEnd Sub\n");
        let parsed = parse(&source(&text)?, ModuleKind::Standard)?;
        assert!(!parsed.syntax_valid(), "accepted {body:?}");
        assert!(parsed.diagnostics.len() <= vba_syntax::MAX_DIAGNOSTICS);
        assert!(parsed.diagnostics.iter().all(|d| d.span.is_some()));
    }
    Ok(())
}
#[test]
fn nesting_tokens_and_recovery_have_hard_limits() -> Result<(), Box<dyn Error>> {
    for expression in [
        format!("{}1{}", "(".repeat(2000), ")".repeat(2000)),
        format!("{}1", "Not ".repeat(2000)),
        (0..2000).map(|_| "1").collect::<Vec<_>>().join(" + "),
        (0..2000).map(|_| "x").collect::<Vec<_>>().join("."),
    ] {
        let parsed = parse(&source(&function(&expression))?, ModuleKind::Standard)?;
        assert!(!parsed.syntax_valid());
        assert!(parsed.diagnostics.iter().any(|d| d.code == "VBA0102"));
    }
    let blocks = format!(
        "Sub Demo()\n{}x=1\n{}End Sub\n",
        "If True Then\n".repeat(2000),
        "End If\n".repeat(2000)
    );
    let parsed = parse(&source(&blocks)?, ModuleKind::Standard)?;
    assert!(!parsed.syntax_valid());
    assert!(parsed.diagnostics.iter().any(|d| d.code == "VBA0102"));
    let lexed = lex(&source(&"x ".repeat(140_000))?);
    assert!(lexed.tokens.len() <= vba_syntax::MAX_TOKENS);
    assert!(lexed.diagnostics.iter().any(|d| d.code == "VBA0102"));
    let parsed = parse(
        &source(&format!("Sub Demo()\n{}End Sub\n", "x=)\n".repeat(1000)))?,
        ModuleKind::Standard,
    )?;
    assert_eq!(parsed.diagnostics.len(), vba_syntax::MAX_DIAGNOSTICS);
    Ok(())
}

#[test]
fn token_budget_admits_modules_within_the_source_cap() -> Result<(), Box<dyn Error>> {
    // A 1 MiB module is legal source; its dense statements must stay parseable.
    // Corpus module modBeranda.bas (~338 KB) lexes to roughly 88k tokens.
    let body = "x = 1\n".repeat(20_000);
    let text = format!("Sub Demo()\n{body}End Sub\n");
    let parsed = parse(&source(&text)?, ModuleKind::Standard)?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
    Ok(())
}

#[test]
fn token_literals_and_newline_variants_preserve_exact_spelling() -> Result<(), Box<dyn Error>> {
    for newline in ["\n", "\r\n", "\r"] {
        let text = format!(
            "Sub Demo(){newline}x = &H2A&: y = &O52: z = .5e+2: s$ = \"é😀\"{newline}End Sub{newline}"
        );
        let file = source(&text)?;
        let parsed = parse(&file, ModuleKind::Standard)?;
        assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
        let body = &parsed.module.procedures.first().ok_or("procedure")?.body;
        let StatementKind::Assign { value, .. } = &body.first().ok_or("assignment")?.kind else {
            return Err("assignment".into());
        };
        assert!(matches!(&value.kind, ExprKind::Number(raw) if raw == "&H2A&"));
        for statement in body {
            assert_eq!(file.position(statement.site.span)?.0, 2);
        }
    }
    Ok(())
}

#[test]
fn truncated_and_generated_inputs_return_bounded_diagnostics() -> Result<(), Box<dyn Error>> {
    let specimen = include_str!("../../../tests/syntax/m1/control.bas");
    for (end, _) in specimen.char_indices().step_by(7) {
        let text = specimen.get(..end).ok_or("boundary")?;
        let result = parse(&source(text)?, ModuleKind::Standard)?;
        assert!(result.diagnostics.len() <= vba_syntax::MAX_DIAGNOSTICS);
    }
    // Deterministic malformed Unicode/token mixtures; this is a regression stress check, not fuzzing.
    let alphabet = [
        'x', ' ', '=', '(', ')', ':', ',', '\r', '\n', '"', '\'', '_', '+', '#', 'é', '😀', '\0',
    ];
    let mut seed = 17usize;
    for _ in 0..1000 {
        let mut text = String::new();
        for _ in 0..80 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            text.push(*alphabet.get(seed % alphabet.len()).ok_or("alphabet")?);
        }
        let result = parse(&source(&text)?, ModuleKind::Standard)?;
        assert!(result.diagnostics.len() <= vba_syntax::MAX_DIAGNOSTICS);
    }
    Ok(())
}

#[test]
fn nested_control_sites_have_unique_ordered_ids_and_exact_spans() -> Result<(), Box<dyn Error>> {
    let file = source(
        "Sub Demo()\nFor i = 1 To 2\nIf i = 1 Then\nx=1: y=2\nElseIf i = 2 Then\nx=3\nElse\nx=4\nEnd If\nNext i\nEnd Sub\n",
    )?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
    let procedure = parsed.module.procedures.first().ok_or("procedure")?;
    let outer = procedure.body.first().ok_or("For")?;
    let StatementKind::For(for_loop) = &outer.kind else {
        return Err("For".into());
    };
    let conditional = for_loop.body.first().ok_or("If")?;
    let StatementKind::If {
        arms,
        otherwise,
        end,
        ..
    } = &conditional.kind
    else {
        return Err("If".into());
    };
    let first = arms.first().ok_or("first arm")?;
    let second = arms.get(1).ok_or("second arm")?;
    assert_eq!(first.site.id, conditional.site.id);
    let sites = [
        outer.site,
        first.site,
        first.body.first().ok_or("x")?.site,
        first.body.get(1).ok_or("y")?.site,
        second.site,
        second.body.first().ok_or("x")?.site,
        otherwise.first().ok_or("else")?.site,
        end.ok_or("End If")?,
        for_loop.next,
        procedure.end,
    ];
    let expected = [
        "For i = 1 To 2",
        "If i = 1 Then",
        "x=1",
        "y=2",
        "ElseIf i = 2 Then",
        "x=3",
        "x=4",
        "End If",
        "Next i",
        "End Sub",
    ];
    for (index, (site, text)) in sites.iter().zip(expected).enumerate() {
        assert_eq!(site.id.ordinal as usize, index);
        assert_eq!(file.slice(site.span)?, text);
    }
    Ok(())
}

#[test]
fn control_nesting_and_all_identifier_positions_are_bounded() -> Result<(), Box<dyn Error>> {
    for body in [
        format!(
            "{}x=1\n{}",
            "If True Then\n".repeat(1000),
            "End If\n".repeat(1000)
        ),
        format!(
            "{}x=1\n{}",
            "For i=1 To 2\n".repeat(1000),
            "Next i\n".repeat(1000)
        ),
        format!("{} = 1", "x".repeat(129)),
        format!("obj.{} = 1", "x".repeat(129)),
        format!("Call obj.{}()", "x".repeat(129)),
    ] {
        let parsed = parse(
            &source(&format!("Sub Demo()\n{body}\nEnd Sub\n"))?,
            ModuleKind::Standard,
        )?;
        assert!(!parsed.syntax_valid());
        assert!(parsed.diagnostics.iter().any(|d| d.code == "VBA0102"));
        assert!(parsed.diagnostics.len() <= vba_syntax::MAX_DIAGNOSTICS);
    }
    Ok(())
}

#[test]
fn control_headers_terminators_and_parameter_metadata_are_preserved() -> Result<(), Box<dyn Error>>
{
    let file = source(include_str!("../../../tests/syntax/m1/control.bas"))?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
    let procedure = parsed.module.procedures.first().ok_or("procedure")?;
    assert!(file.slice(procedure.span)?.starts_with("Public Function"));
    let optional = procedure.parameters.get(1).ok_or("optional parameter")?;
    assert!(optional.optional && optional.by_val && optional.default.is_some());
    let statement = procedure.body.get(2).ok_or("For statement")?;
    let StatementKind::For(loop_) = &statement.kind else {
        return Err("For".into());
    };
    assert_eq!(
        file.slice(statement.site.span)?,
        "For i = 1 To Limit Step amount"
    );
    assert_eq!(file.slice(loop_.next.span)?, "Next i");
    assert!(loop_.next.id.ordinal > statement.site.id.ordinal);
    let StatementKind::If { arms, end, .. } = &loop_.body.first().ok_or("If")?.kind else {
        return Err("If".into());
    };
    assert_eq!(arms.len(), 2);
    let elseif = arms.get(1).ok_or("ElseIf")?;
    assert_eq!(file.slice(elseif.site.span)?, "ElseIf i = 1 Then");
    assert_eq!(file.slice(end.ok_or("End If")?.span)?, "End If");
    Ok(())
}

#[test]
fn with_statement_preserves_receiver_leading_dots_and_end_site() -> Result<(), Box<dyn Error>> {
    let file = source(
        "Function Answer() As Long\nWith Worksheets(1)\n.Cells(1, 1).Value = 7\nAnswer = .Value\nEnd With\nEnd Function\n",
    )?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
    let procedure = parsed.module.procedures.first().ok_or("procedure")?;
    let statement = procedure.body.first().ok_or("With")?;
    let StatementKind::With {
        receiver,
        body,
        end,
    } = &statement.kind
    else {
        return Err("With".into());
    };
    assert_eq!(file.slice(statement.site.span)?, "With Worksheets(1)");
    assert_eq!(file.slice(receiver.span)?, "Worksheets(1)");
    assert_eq!(body.len(), 2);
    assert_eq!(file.slice(end.span)?, "End With");
    // The leading-dot assignment targets a WithReceiver-rooted member chain.
    let StatementKind::Assign { target, .. } = &body.first().ok_or("assign")?.kind else {
        return Err("assign".into());
    };
    let ExprKind::Member { target, .. } = &target.kind else {
        return Err("member target".into());
    };
    let ExprKind::Apply { target, .. } = &target.kind else {
        return Err("apply".into());
    };
    let ExprKind::Member { target, .. } = &target.kind else {
        return Err("member receiver".into());
    };
    assert!(matches!(target.kind, ExprKind::WithReceiver));
    Ok(())
}

#[test]
fn nested_with_bodies_and_call_shaped_leading_dots_parse() -> Result<(), Box<dyn Error>> {
    let file = source(
        "Sub Demo()\nWith ThisWorkbook\nWith .Worksheets(\"Data\")\n.Range(.Cells(1, 1), .Cells(2, 2)).ClearContents\nEnd With\nEnd With\nEnd Sub\n",
    )?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
    let procedure = parsed.module.procedures.first().ok_or("procedure")?;
    let StatementKind::With { body, .. } = &procedure.body.first().ok_or("With")?.kind else {
        return Err("With".into());
    };
    let StatementKind::With { receiver, .. } = &body.first().ok_or("inner With")?.kind else {
        return Err("inner With".into());
    };
    let ExprKind::Apply { target, .. } = &receiver.kind else {
        return Err("inner receiver".into());
    };
    let ExprKind::Member { target, .. } = &target.kind else {
        return Err("inner member".into());
    };
    assert!(matches!(target.kind, ExprKind::WithReceiver));
    Ok(())
}

#[test]
fn implicit_call_spaced_dot_starts_with_receiver_argument() -> Result<(), Box<dyn Error>> {
    // Corpus shape: `TulisTeks .CellS(1, 4), noPP` inside a With block. The dot after the
    // procedure name is separated by whitespace, so it opens the first with-receiver
    // argument instead of extending the call target's member chain.
    let file = source("Sub Demo()\nWith ws\nTulisTeks .CellS(1, 4), noPP\nEnd With\nEnd Sub\n")?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
    let StatementKind::With { body, .. } = &parsed
        .module
        .procedures
        .first()
        .ok_or("procedure")?
        .body
        .first()
        .ok_or("With")?
        .kind
    else {
        return Err("With".into());
    };
    let StatementKind::Call {
        target,
        arguments,
        explicit,
        ..
    } = &body.first().ok_or("call")?.kind
    else {
        return Err("call".into());
    };
    assert!(!explicit);
    let ExprKind::Name(name) = &target.kind else {
        return Err("call target".into());
    };
    assert_eq!(name.spelling, "TulisTeks");
    assert_eq!(arguments.len(), 2);
    let first = arguments.first().ok_or("first argument")?;
    let ExprKind::Apply {
        target: applied,
        arguments: call_args,
    } = &first.value.as_ref().ok_or("first argument value")?.kind
    else {
        return Err("first argument apply".into());
    };
    let ExprKind::Member { target, .. } = &applied.kind else {
        return Err("apply receiver".into());
    };
    assert!(matches!(target.kind, ExprKind::WithReceiver));
    assert_eq!(call_args.len(), 2);
    // An unspaced dot keeps grammar member chain behavior. Unspaced implicit calls with
    // parenthesized arguments (Name.Member(1, 4)) are outside the M1 subset and stay
    // fail-closed; the corpus uses the spaced with-receiver form.
    let joined = source("Sub Demo()\nWith ws\nTulisTeks.CellS\nEnd With\nEnd Sub\n")?;
    let parsed_joined = parse(&joined, ModuleKind::Standard)?;
    assert!(
        parsed_joined.syntax_valid(),
        "{:?}",
        parsed_joined.diagnostics
    );
    let StatementKind::With {
        body: joined_body, ..
    } = &parsed_joined
        .module
        .procedures
        .first()
        .ok_or("procedure")?
        .body
        .first()
        .ok_or("With")?
        .kind
    else {
        return Err("With".into());
    };
    let StatementKind::Call { target, .. } = &joined_body.first().ok_or("call")?.kind else {
        return Err("call".into());
    };
    let ExprKind::Member { target, .. } = &target.kind else {
        return Err("joined member chain".into());
    };
    let ExprKind::Name(name) = &target.kind else {
        return Err("joined root".into());
    };
    assert_eq!(name.spelling, "TulisTeks");
    Ok(())
}

#[test]
fn unterminated_with_records_a_diagnostic() -> Result<(), Box<dyn Error>> {
    let file = source("Sub Demo()\nWith Worksheets(1)\n.Cells(1, 1).Value = 7\nEnd Sub\n")?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(!parsed.syntax_valid());
    Ok(())
}

#[test]
fn do_loop_while_parses() -> Result<(), Box<dyn Error>> {
    let file = source(
        "Sub Spin(seed As Long)\nDim total As Long\nDo While (total Mod 64) <> 56\ntotal = total + seed\nLoop\nEnd Sub\n",
    )?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
    let procedure = parsed.module.procedures.first().ok_or("procedure")?;
    let StatementKind::Do(loop_) = &procedure.body.last().ok_or("Do")?.kind else {
        return Err("Do".into());
    };
    assert!(matches!(loop_.kind, DoKind::While));
    assert_eq!(file.slice(loop_.end.span)?, "Loop");
    assert_eq!(loop_.body.len(), 1);
    let StatementKind::Assign { .. } = &loop_.body.first().ok_or("assign")?.kind else {
        return Err("assign".into());
    };
    Ok(())
}

#[test]
fn do_loop_until_and_nested_do_terminators_parse() -> Result<(), Box<dyn Error>> {
    let file = source(
        "Sub Demo()\nDim x As Long\nDo Until x > 9\nx = x + 1\nDo Until x > 3\nx = x + 1\nLoop\nLoop\nEnd Sub\n",
    )?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
    let procedure = parsed.module.procedures.first().ok_or("procedure")?;
    let StatementKind::Do(outer) = &procedure.body.last().ok_or("Do")?.kind else {
        return Err("outer Do".into());
    };
    assert!(matches!(outer.kind, DoKind::Until));
    let StatementKind::Do(inner) = &outer.body.get(1).ok_or("inner Do")?.kind else {
        return Err("inner Do".into());
    };
    assert!(matches!(inner.kind, DoKind::Until));
    assert_eq!(inner.body.len(), 1);
    Ok(())
}

#[test]
fn bare_do_loop_parses_as_forever_and_exit_do_is_recognized() -> Result<(), Box<dyn Error>> {
    let file =
        source("Sub Demo()\nDim i As Long\nDo\ni = i + 1\nIf i > 3 Then Exit Do\nLoop\nEnd Sub\n")?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
    let procedure = parsed.module.procedures.first().ok_or("procedure")?;
    let StatementKind::Do(loop_) = &procedure.body.last().ok_or("Do")?.kind else {
        return Err("Do".into());
    };
    assert!(matches!(loop_.kind, DoKind::Forever));
    assert!(loop_.condition.is_none());
    assert_eq!(file.slice(loop_.end.span)?, "Loop");
    assert_eq!(loop_.body.len(), 2);
    let StatementKind::If {
        single_line: true,
        arms,
        ..
    } = &loop_.body.last().ok_or("if")?.kind
    else {
        return Err("if".into());
    };
    let StatementKind::Exit(exit) = &arms.first().ok_or("arm")?.body.first().ok_or("exit")?.kind
    else {
        return Err("exit".into());
    };
    assert!(matches!(exit, ExitKind::Do));
    Ok(())
}

#[test]
fn bare_do_without_loop_terminator_is_fail_closed() -> Result<(), Box<dyn Error>> {
    let file = source("Sub Demo()\nx = 1\nDo\nEnd Sub\n")?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(!parsed.syntax_valid());
    let file = source("Sub Demo()\nDo\nx = 1\nEnd Sub\n")?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(!parsed.syntax_valid());
    Ok(())
}

#[test]
fn conditional_compilation_vba7_keeps_ptrsafe_declares() -> Result<(), Box<dyn Error>> {
    let file = source(
        "#If VBA7 Then\nPrivate Declare PtrSafe Sub Sleep Lib \"kernel32\" (ByVal ms As Long)\n#Else\nPrivate Declare Sub Sleep Lib \"kernel32\" (ByVal ms As Long)\n#End If\nSub Demo()\nEnd Sub\n",
    )?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
    assert!(
        parsed
            .module
            .procedures
            .iter()
            .any(|p| p.name.spelling.eq_ignore_ascii_case("Sleep"))
    );
    Ok(())
}

#[test]
fn conditional_compilation_unknown_branch_is_fail_closed() -> Result<(), Box<dyn Error>> {
    let file = source("#If MadeUpToken Then\nDim x As Long\n#End If\nSub Demo()\nEnd Sub\n")?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(!parsed.syntax_valid());
    assert!(parsed.diagnostics.iter().any(|d| d.code == "VBA0001"));
    Ok(())
}

#[test]
fn select_case_desugars_to_if_with_single_line_and_multi_pattern_arms() -> Result<(), Box<dyn Error>>
{
    let file = source(
        "Sub Pick(code As Long)\nSelect Case code\nCase 1: code = 2\nCase 2, 3\ncode = 4\nCase Else\ncode = 0\nEnd Select\nEnd Sub\n",
    )?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
    let procedure = parsed.module.procedures.first().ok_or("procedure")?;
    let StatementKind::If {
        arms,
        otherwise,
        end,
        ..
    } = &procedure.body.first().ok_or("Select")?.kind
    else {
        return Err("desugared If".into());
    };
    let end = end.as_ref().ok_or("End Select")?;
    assert_eq!(file.slice(end.span)?, "End Select");
    assert_eq!(arms.len(), 2);
    let arm0 = arms.first().ok_or("arm0")?;
    let arm1 = arms.get(1).ok_or("arm1")?;
    let ExprKind::Binary { op, .. } = &arm0.condition.kind else {
        return Err("arm0 equality".into());
    };
    assert_eq!(op, "=");
    let ExprKind::Binary { op, .. } = &arm1.condition.kind else {
        return Err("arm1 chain".into());
    };
    assert_eq!(op, "or");
    for (arm, subject) in arms.iter().zip([2i16, 4]) {
        assert_eq!(arm.body.len(), 1);
        let StatementKind::Assign { value, .. } = &arm.body.first().ok_or("assign")?.kind else {
            return Err("assign".into());
        };
        assert!(
            matches!(&value.kind, ExprKind::Number(n) if n.parse::<i16>() == Ok(subject)),
            "arm body value"
        );
    }
    assert!(!otherwise.is_empty());
    Ok(())
}

#[test]
fn select_case_after_case_else_is_fail_closed() -> Result<(), Box<dyn Error>> {
    let file = source(
        "Sub Pick(code As Long)\nSelect Case code\nCase Else\ncode = 0\nCase 1\ncode = 2\nEnd Select\nEnd Sub\n",
    )?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(!parsed.syntax_valid());
    Ok(())
}

#[test]
fn file_io_statements_parse_with_a_file_number_after_as() -> Result<(), Box<dyn Error>> {
    // Corpus shape: the `#` in `As #fno` marks a file number, so it must not open a
    // date literal (which used to fail with "unterminated date literal").
    let file = source(
        "Sub Export(fPath As String)\nDim fno As Integer, baris As String\nfno = FreeFile\nOpen fPath For Output As #fno\nPrint #fno, baris\nClose #fno\nEnd Sub\n",
    )?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
    let body = &parsed.module.procedures.first().ok_or("procedure")?.body;
    let kinds: Vec<&StatementKind> = body.iter().map(|s| &s.kind).collect();
    assert!(
        matches!(kinds.get(2), Some(StatementKind::FileOpen { mode, .. }) if *mode == vba_syntax::FileOpenMode::Output),
        "{kinds:?}"
    );
    assert!(
        matches!(kinds.get(3), Some(StatementKind::FilePrint { .. })),
        "{kinds:?}"
    );
    assert!(
        matches!(kinds.get(4), Some(StatementKind::FileClose(_))),
        "{kinds:?}"
    );
    Ok(())
}

#[test]
fn line_input_and_mkdir_parse() -> Result<(), Box<dyn Error>> {
    let file = source(
        "Sub LoadCsv(folder As String)\nDim fno As Integer, baris As String\nOpen \"in.csv\" For Input As #fno\nLine Input #fno, baris\nClose #fno\nIf Dir(folder, vbDirectory) = \"\" Then MkDir folder\nEnd Sub\n",
    )?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
    let body = &parsed.module.procedures.first().ok_or("procedure")?.body;
    assert!(
        matches!(
            body.get(2).map(|s| &s.kind),
            Some(StatementKind::LineInput { .. })
        ),
        "line input"
    );
    let StatementKind::If { arms, .. } = &body.get(4).ok_or("if")?.kind else {
        return Err("if".into());
    };
    let arm = arms.first().ok_or("arm")?;
    assert!(
        matches!(
            arm.body.first().map(|s| &s.kind),
            Some(StatementKind::MkDir(_))
        ),
        "mkdir"
    );
    Ok(())
}

#[test]
fn file_number_hash_does_not_swap_a_trailing_string_hash() -> Result<(), Box<dyn Error>> {
    // `Print #f, "#"` used to scan `#1, ... "` as one date literal because the
    // scanner looked for the next `#` anywhere on the line.
    let text = "Sub Dump(f As Integer)\nPrint #f, \"#\" & \"x\"\nClose #f\nEnd Sub\n";
    let file = source(text)?;
    let lexed = lex(&file);
    assert!(lexed.diagnostics.is_empty(), "{:?}", lexed.diagnostics);
    let rebuilt = lexed
        .tokens
        .iter()
        .map(|t| t.text(&file))
        .collect::<Result<Vec<_>, _>>()?
        .concat();
    assert_eq!(rebuilt, text);
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
    Ok(())
}

#[test]
fn write_file_statement_parses_with_a_file_number_after_hash() -> Result<(), Box<dyn Error>> {
    let file = source("Sub Export(fno As Integer, value As String)\nWrite #fno, value\nEnd Sub\n")?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
    let body = &parsed.module.procedures.first().ok_or("procedure")?.body;
    assert!(
        matches!(
            body.first().map(|s| &s.kind),
            Some(StatementKind::FileWrite { .. })
        ),
        "{body:?}"
    );
    Ok(())
}

#[test]
fn date_literals_still_lex_in_expression_position() -> Result<(), Box<dyn Error>> {
    let file = source(
        "Sub Stamp()\nDim t As Date\nt = #3/1/2026#\nIf t > #1/1/2000# Then t = #2/2/2026 10:30:00#\nEnd Sub\n",
    )?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
    let body = &parsed.module.procedures.first().ok_or("procedure")?.body;
    let StatementKind::Assign { value, .. } = &body.get(1).ok_or("assign")?.kind else {
        return Err("assign".into());
    };
    assert!(matches!(&value.kind, ExprKind::Date(text) if text == "3/1/2026"));
    Ok(())
}

#[test]
fn file_io_clauses_outside_the_subset_fail_closed() -> Result<(), Box<dyn Error>> {
    for text in [
        "Sub A()\nOpen \"x\" For Binary As #1\nEnd Sub\n",
        "Sub B()\nOpen \"x\" For Output Access Write As #1\nEnd Sub\n",
        "Sub C()\nPrint \"hi\"\nEnd Sub\n",
        "Sub D()\nClose\nEnd Sub\n",
        "Sub E()\nClose #1, #2\nEnd Sub\n",
    ] {
        let parsed = parse(&source(text)?, ModuleKind::Standard)?;
        assert!(!parsed.syntax_valid(), "{text}");
    }
    Ok(())
}

#[test]
fn record_type_declaration_keeps_visibility_fields_and_order() -> Result<(), Box<dyn Error>> {
    let file = source(
        "Public Type TPeserta\nNik As String\nBatas(1 To 3) As Long\nAktif As Boolean\nEnd Type\nSub Demo()\nDim p As TPeserta\nEnd Sub\n",
    )?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
    let record = parsed.module.types.first().ok_or("record type")?;
    assert!(matches!(record.visibility, vba_syntax::Visibility::Public));
    assert_eq!(record.name.spelling, "TPeserta");
    let fields: Vec<&str> = record
        .fields
        .iter()
        .map(|f| f.name.spelling.as_str())
        .collect();
    assert_eq!(fields, ["Nik", "Batas", "Aktif"]);
    let nik = record.fields.first().ok_or("nik")?;
    assert_eq!(nik.ty.spelling, "String");
    assert!(nik.dimensions.is_none());
    let batas = record.fields.get(1).ok_or("batas")?;
    assert_eq!(batas.dimensions.as_ref().map(|d| d.len()), Some(1));
    let aktif = record.fields.get(2).ok_or("aktif")?;
    assert_eq!(aktif.ty.spelling, "Boolean");
    let body = &parsed.module.procedures.first().ok_or("procedure")?.body;
    let StatementKind::Declare(declarations) = &body.first().ok_or("declare")?.kind else {
        return Err("local declaration".into());
    };
    assert_eq!(
        declarations
            .first()
            .ok_or("declaration")?
            .ty
            .as_ref()
            .ok_or("type")?
            .spelling,
        "TPeserta"
    );
    Ok(())
}

#[test]
fn private_record_type_defaults_and_empty_field_list_fail_closed() -> Result<(), Box<dyn Error>> {
    let private = parse(
        &source("Private Type TItem\nId As Long\nEnd Type\nSub A()\nEnd Sub\n")?,
        ModuleKind::Standard,
    )?;
    assert!(private.syntax_valid(), "{:?}", private.diagnostics);
    assert!(matches!(
        private.module.types.first().ok_or("record")?.visibility,
        vba_syntax::Visibility::Private
    ));
    for text in [
        "Type T\nEnd Type\nSub A()\nEnd Sub\n",
        "Type T\nCount\nEnd Type\nSub A()\nEnd Sub\n",
        "Type T\nId As Long\nSub A()\nEnd Sub\n",
        "Sub A()\nType T\nId As Long\nEnd Type\nEnd Sub\n",
    ] {
        let parsed = parse(&source(text)?, ModuleKind::Standard)?;
        assert!(!parsed.syntax_valid(), "{text}");
    }
    Ok(())
}

#[test]
fn function_array_result_suffix_sets_result_array_flag() -> Result<(), Box<dyn Error>> {
    let file = source(
        "Function Items() As String()\nEnd Function\nFunction One() As Long\nEnd Function\nSub Plain()\nEnd Sub\n",
    )?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
    let items = parsed.module.procedures.first().ok_or("items")?;
    assert_eq!(items.result_type.as_ref().ok_or("type")?.spelling, "String");
    assert!(items.result_array);
    let one = parsed.module.procedures.get(1).ok_or("one")?;
    assert_eq!(one.result_type.as_ref().ok_or("type")?.spelling, "Long");
    assert!(!one.result_array);
    let plain = parsed.module.procedures.get(2).ok_or("plain")?;
    assert!(plain.result_type.is_none());
    assert!(!plain.result_array);
    Ok(())
}

#[test]
fn record_field_type_suffix_array_is_fail_closed() -> Result<(), Box<dyn Error>> {
    for text in [
        "Type T\nId As Long()\nEnd Type\nSub A()\nEnd Sub\n",
        "Sub A()\nDim x As Long()\nEnd Sub\n",
    ] {
        let parsed = parse(&source(text)?, ModuleKind::Standard)?;
        assert!(!parsed.syntax_valid(), "{text}");
    }
    Ok(())
}
