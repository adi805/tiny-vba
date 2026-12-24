//! Host-configured clock and date-conversion services reaching IDE VM sessions.
use std::error::Error;
use vba_ide::{Action, Host, Ide, Mode, NoHost};
use vba_runtime::{ClockService, DateConversionService, Result as RuntimeResult};
use vba_values::VbaString;
type R<T = ()> = Result<T, Box<dyn Error>>;
fn tick(ide: &mut Ide, host: &mut impl Host) -> R {
    for _ in 0..1000 {
        if !matches!(ide.mode(), Mode::Running | Mode::Waiting) {
            return Ok(());
        }
        ide.tick(host)?;
    }
    Err("execution failed to reach a boundary".into())
}
fn run_to_completion(ide: &mut Ide) -> R<Vec<String>> {
    ide.dispatch(Action::Run, &mut NoHost)?;
    tick(ide, &mut NoHost)?;
    assert_eq!(ide.mode(), Mode::Completed, "{:?}", ide.diagnostics);
    let output: Vec<String> = ide.output().iter().map(|s| s.trim().to_owned()).collect();
    Ok(output)
}
struct FixedClock;
impl ClockService for FixedClock {
    fn service_id(&self) -> &str {
        "test-fixed-clock"
    }
    fn now_serial(&self) -> RuntimeResult<f64> {
        Ok(46023.5)
    }
}
struct FixedDateConversion;
impl DateConversionService for FixedDateConversion {
    fn service_id(&self) -> &str {
        "test-fixed-date-conversion"
    }
    fn parse_date(
        &self,
        text: &VbaString,
        locale: &str,
        calendar: &str,
    ) -> RuntimeResult<Option<f64>> {
        let _ = (locale, calendar);
        Ok(
            if text.units() == "fixed-date".encode_utf16().collect::<Vec<u16>>() {
                Some(46023.0)
            } else {
                None
            },
        )
    }
}
#[test]
fn configured_clock_service_reaches_ide_vm_sessions() -> R {
    let mut ide = Ide::new();
    ide.configure_clock_service(std::sync::Arc::new(FixedClock))?;
    ide.add_module(
        "Clock.bas",
        "Public Sub Main()\nDebug.Print CLng(Now)\nDebug.Print CLng(Date)\nEnd Sub\n",
    )?;
    let output = run_to_completion(&mut ide)?;
    assert!(
        output.iter().any(|s| s == "46024"),
        "Now output: {output:?}"
    );
    assert!(
        output.iter().any(|s| s == "46023"),
        "Date output: {output:?}"
    );
    Ok(())
}
#[test]
fn configured_date_conversion_service_reaches_ide_vm_sessions() -> R {
    let mut ide = Ide::new();
    ide.configure_date_conversion_service(std::sync::Arc::new(FixedDateConversion))?;
    ide.add_module(
        "Convert.bas",
        "Public Sub Main()\nDebug.Print CLng(DateValue(\"fixed-date\"))\nEnd Sub\n",
    )?;
    let output = run_to_completion(&mut ide)?;
    assert!(
        output.iter().any(|s| s == "46023"),
        "DateValue output: {output:?}"
    );
    Ok(())
}
#[test]
fn clock_service_rejection_keeps_explicit_error() -> R {
    let mut ide = Ide::new();
    ide.add_module(
        "NoService.bas",
        "Public Sub Main()\nDebug.Print CLng(Now)\nEnd Sub\n",
    )?;
    ide.dispatch(Action::Run, &mut NoHost)?;
    tick(&mut ide, &mut NoHost)?;
    assert_eq!(ide.mode(), Mode::Failed, "{:?}", ide.diagnostics);
    assert!(
        ide.diagnostics
            .iter()
            .any(|d| d.message.contains("clock-service-unavailable")),
        "{:?}",
        ide.diagnostics
    );
    Ok(())
}
