//! Opt-in complete EN16931 CII Schematron execution using Saxon-HE.
//!
//! Completeness is limited to the bundled CEN rules, not XRechnung, other CIUS,
//! Factur-X profile-specific business rules, or PDF/A. Java and its classpath
//! are caller-managed trusted executables; no engine is downloaded at runtime.

use std::ffi::OsString;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::{
    resolve_schemas_dir, ValidationIssue, ValidationResult, ValidationSeverity, ValidationSource,
};
use crate::error::ValidationError;
use crate::parser::shared::unqualified_attribute;

const SVRL: &str = "http://purl.oclc.org/dsdl/svrl";
const MAX_OUTPUT: u64 = 16 * 1024 * 1024;
static NEXT_WORK_DIR: AtomicUsize = AtomicUsize::new(0);

/// Explicit local Saxon-HE installation and per-invocation deadline.
/// Include Saxon and its required dependencies (for example xmlresolver) in
/// `classpath`, using the platform classpath separator.
pub struct SaxonValidator {
    pub java: PathBuf,
    pub classpath: OsString,
    pub timeout: Duration,
}

impl SaxonValidator {
    /// Evaluate every bundled EN16931 CII rule using XSLT 2.0.
    ///
    /// This is Schematron-only: run `validate_cii_xsd` separately as well.
    /// Malformed input, DTDs, wrong roots, missing engines, nonzero process exits,
    /// timeouts and malformed reports return errors, never a valid result.
    /// Invoice bytes and reports are temporarily stored in a private directory.
    pub fn validate_en16931(&self, xml: &[u8]) -> Result<ValidationResult, ValidationError> {
        let input = std::str::from_utf8(xml).map_err(engine)?;
        // roxmltree defaults to rejecting DTDs. Reject before Java sees input.
        let doc = roxmltree::Document::parse(input).map_err(engine)?;
        if !doc.root_element().has_tag_name((
            "urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100",
            "CrossIndustryInvoice",
        )) {
            return Err(engine("Expected a CII CrossIndustryInvoice root"));
        }
        if self.timeout.is_zero() {
            return Err(engine("Saxon timeout must be greater than zero"));
        }
        let stylesheet = resolve_schemas_dir()?.join("schematron/en16931-cii.xslt");
        if !stylesheet.is_file() {
            return Err(ValidationError::SchemaLoad(
                "Missing en16931-cii.xslt".into(),
            ));
        }
        let dir = WorkDir::create()?;
        let source = dir.0.join("invoice.xml");
        let report = dir.0.join("report.xml");
        let stderr = dir.0.join("stderr.txt");
        fs::write(&source, xml).map_err(engine)?;
        let mut command = Command::new(&self.java);
        command
            .arg("-cp")
            .arg(&self.classpath)
            .arg("net.sf.saxon.Transform")
            .args(["-ext:off", "-dtd:off", "-xi:off"])
            .arg(path_arg("-s:", &source))
            .arg(path_arg("-xsl:", &stylesheet))
            .arg(path_arg("-o:", &report))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(File::create(&stderr).map_err(engine)?);
        let mut child = command
            .spawn()
            .map_err(|e| engine(format!("Cannot start Saxon: {e}")))?;
        let started = Instant::now();
        loop {
            let oversized = [&report, &stderr].iter().any(|p| {
                fs::metadata(p)
                    .map(|m| m.len() > MAX_OUTPUT)
                    .unwrap_or(false)
            });
            if oversized || started.elapsed() >= self.timeout {
                let _ = child.kill();
                let _ = child.wait();
                return Err(engine(if oversized {
                    "Saxon output exceeds 16 MiB"
                } else {
                    "Saxon timed out"
                }));
            }
            match child.try_wait() {
                Ok(Some(status)) => {
                    if !status.success() {
                        // Do not expose invoice data that the engine may echo to stderr.
                        return Err(engine(format!("Saxon exited with {status}")));
                    }
                    break;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(10)),
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(engine(e));
                }
            }
        }
        read_output(&report, &stderr)
    }
}

// Recheck both files after exit: the process may write between the final poll
// and try_wait. This is a rejection threshold, not a hard cap on disk usage.
fn read_output(report: &Path, stderr: &Path) -> Result<ValidationResult, ValidationError> {
    for path in [report, stderr] {
        if fs::metadata(path).map_err(engine)?.len() > MAX_OUTPUT {
            return Err(engine("Saxon output exceeds 16 MiB"));
        }
    }
    parse_svrl(&fs::read_to_string(report).map_err(engine)?)
}

fn path_arg(prefix: &str, path: &Path) -> OsString {
    let mut arg = OsString::from(prefix);
    arg.push(path);
    arg
}

fn engine(e: impl std::fmt::Display) -> ValidationError {
    ValidationError::Engine(e.to_string())
}

struct WorkDir(PathBuf);
impl WorkDir {
    fn create() -> Result<Self, ValidationError> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(engine)?
            .as_nanos();
        // Clock resolution can be coarser than concurrent validation calls.
        let sequence = NEXT_WORK_DIR.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "zugferd-saxon-{}-{stamp}-{sequence}",
            std::process::id()
        ));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&path).map_err(engine)?;
        Ok(Self(path))
    }
}
impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn parse_svrl(xml: &str) -> Result<ValidationResult, ValidationError> {
    let doc = roxmltree::Document::parse(xml).map_err(engine)?;
    let root = doc.root_element();
    if !root.has_tag_name((SVRL, "schematron-output")) {
        return Err(engine("Expected SVRL schematron-output"));
    }
    if !root
        .children()
        .any(|n| n.has_tag_name((SVRL, "fired-rule")))
    {
        return Err(engine("SVRL contains no fired rules"));
    }
    let mut issues = Vec::new();
    for node in root.children().filter(|n| n.is_element()) {
        let failure = node.has_tag_name((SVRL, "failed-assert"));
        let report = node.has_tag_name((SVRL, "successful-report"));
        if !failure && !report {
            continue;
        } // SchXslt metadata is not a finding.
        let severity = match unqualified_attribute(node, "flag")
            .or_else(|| unqualified_attribute(node, "role"))
        {
            Some("warning") => ValidationSeverity::Warning,
            Some("info" | "information" | "notice") => ValidationSeverity::Notice,
            Some("fatal" | "error") => ValidationSeverity::Error,
            None if report => ValidationSeverity::Warning,
            _ => ValidationSeverity::Error,
        };
        let message = node
            .children()
            .filter(|n| n.has_tag_name((SVRL, "text")))
            .flat_map(|n| n.descendants())
            .filter(|n| n.is_text())
            .filter_map(|n| n.text())
            .collect::<String>();
        issues.push(ValidationIssue {
            rule_id: unqualified_attribute(node, "id").map(str::to_owned),
            severity,
            message: message.trim().to_owned(),
            line: None,
            source: ValidationSource::Schematron,
        });
    }
    Ok(ValidationResult {
        valid: !issues
            .iter()
            .any(|i| i.severity == ValidationSeverity::Error),
        issues,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn namespace_attributes_svrl_severity_and_id() {
        for severity in ["flag", "role"] {
            for collision in [false, true] {
                let ordinary = if collision {
                    format!("{severity}=\"error\" id=\"REAL\"")
                } else {
                    String::new()
                };
                let xml = format!(
                    r#"<svrl:schematron-output xmlns:svrl="http://purl.oclc.org/dsdl/svrl" xmlns:e="urn:extension">
                    <svrl:fired-rule context="/"/>
                    <svrl:failed-assert e:{severity}="warning" e:id="FOREIGN" {ordinary}><svrl:text>Failure</svrl:text></svrl:failed-assert>
                    </svrl:schematron-output>"#
                );
                let result = parse_svrl(&xml).unwrap();
                assert!(!result.valid);
                assert_eq!(result.issues[0].severity, ValidationSeverity::Error);
                assert_eq!(
                    result.issues[0].rule_id.as_deref(),
                    collision.then_some("REAL")
                );
            }
        }
        let xml = r#"<svrl:schematron-output xmlns:svrl="http://purl.oclc.org/dsdl/svrl" xmlns:e="urn:extension">
            <svrl:fired-rule context="/"/>
            <svrl:failed-assert e:flag="error" role="warning" id="W"><svrl:text>Warning</svrl:text></svrl:failed-assert>
            </svrl:schematron-output>"#;
        assert!(parse_svrl(xml).unwrap().valid);
    }

    #[test]
    fn svrl_metadata_is_not_an_error_and_warnings_remain_separate() {
        let xml = r#"<svrl:schematron-output xmlns:svrl="http://purl.oclc.org/dsdl/svrl"
          xmlns:schxslt="https://doi.org/10.5281/zenodo.1495494">
          <svrl:metadata><schxslt:metadata/></svrl:metadata><svrl:active-pattern/><svrl:fired-rule context="/"/>
          <svrl:failed-assert id="W" flag="warning"><svrl:text>A <b>warning</b></svrl:text></svrl:failed-assert>
          </svrl:schematron-output>"#;
        let result = parse_svrl(xml).unwrap();
        assert!(result.is_complete_valid());
        assert_eq!(result.issues.len(), 1);
        assert_eq!(result.issues[0].message, "A warning");
    }

    #[test]
    fn malformed_empty_wrong_namespace_and_unfired_reports_fail() {
        for xml in [
            "",
            "<broken",
            "<schematron-output/>",
            r#"<schematron-output xmlns="http://purl.oclc.org/dsdl/svrl"/>"#,
        ] {
            assert!(parse_svrl(xml).is_err());
        }
    }

    #[test]
    fn unclassified_failed_assert_is_an_error() {
        let result = parse_svrl(
            r#"<schematron-output xmlns="http://purl.oclc.org/dsdl/svrl">
          <fired-rule/><failed-assert id="BR-1"><text>bad</text></failed-assert>
          </schematron-output>"#,
        )
        .unwrap();
        assert!(!result.valid);
        assert!(result.is_complete());
    }

    #[test]
    fn missing_engine_and_unsafe_input_fail() {
        let validator = SaxonValidator {
            java: "/nonexistent/zugferd-java".into(),
            classpath: "none".into(),
            timeout: Duration::from_secs(1),
        };
        let golden = include_bytes!("../../tests/golden/en16931/invoice.xml");
        assert!(validator
            .validate_en16931(golden)
            .unwrap_err()
            .to_string()
            .contains("Cannot start Saxon"));
        assert!(validator.validate_en16931(b"<wrong/>").is_err());
        assert!(validator
            .validate_en16931(br#"<!DOCTYPE rsm:CrossIndustryInvoice [<!ENTITY y SYSTEM "file:///etc/passwd">]><rsm:CrossIndustryInvoice xmlns:rsm="urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100">&y;</rsm:CrossIndustryInvoice>"#)
            .is_err());
    }

    #[cfg(unix)]
    #[test]
    fn process_failure_timeout_and_missing_or_malformed_output_fail() {
        use std::os::unix::fs::PermissionsExt;
        let dir = WorkDir::create().unwrap();
        let java = dir.0.join("fake-java");
        let golden = include_bytes!("../../tests/golden/en16931/invoice.xml");
        for (script, expected) in [
            ("exit 7", "Saxon exited"),
            ("exec sleep 10", "Saxon timed out"),
            ("exit 0", "validation engine error"),
            (
                "for arg; do case \"$arg\" in -o:*) printf broken > \"${arg#-o:}\";; esac; done",
                "validation engine error",
            ),
        ] {
            fs::write(&java, format!("#!/bin/sh\n{script}\n")).unwrap();
            fs::set_permissions(&java, fs::Permissions::from_mode(0o700)).unwrap();
            let validator = SaxonValidator {
                java: java.clone(),
                classpath: "unused".into(),
                timeout: Duration::from_millis(100),
            };
            let error = validator.validate_en16931(golden).unwrap_err().to_string();
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn concurrent_validations_have_distinct_work_directories() {
        let directories = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..32).map(|_| scope.spawn(WorkDir::create)).collect();
            workers
                .into_iter()
                .map(|worker| worker.join().unwrap().unwrap())
                .collect::<Vec<_>>()
        });
        let paths: std::collections::HashSet<_> = directories.iter().map(|d| &d.0).collect();
        assert_eq!(paths.len(), directories.len());
    }

    const VALID_REPORT: &str = r#"<svrl:schematron-output xmlns:svrl="http://purl.oclc.org/dsdl/svrl"><svrl:fired-rule context="/"/></svrl:schematron-output>"#;

    #[test]
    fn post_exit_checks_both_output_sizes() {
        let dir = WorkDir::create().unwrap();
        let report = dir.0.join("report.xml");
        let stderr = dir.0.join("stderr.txt");
        fs::write(&report, VALID_REPORT).unwrap();
        let file = File::create(&stderr).unwrap();
        file.set_len(MAX_OUTPUT).unwrap();
        assert!(read_output(&report, &stderr).unwrap().is_complete_valid());
        // Deterministic reproduction of stderr growing after the final poll.
        file.set_len(MAX_OUTPUT + 1).unwrap();
        assert!(read_output(&report, &stderr)
            .unwrap_err()
            .to_string()
            .contains("exceeds 16 MiB"));
        file.set_len(0).unwrap();
        File::create(&report)
            .unwrap()
            .set_len(MAX_OUTPUT + 1)
            .unwrap();
        assert!(read_output(&report, &stderr)
            .unwrap_err()
            .to_string()
            .contains("exceeds 16 MiB"));
    }

    #[cfg(unix)]
    #[test]
    fn process_outputs_and_private_directory_are_cleaned_up() {
        use std::os::unix::fs::PermissionsExt;
        let dir = WorkDir::create().unwrap();
        assert_eq!(
            fs::metadata(&dir.0).unwrap().permissions().mode() & 0o777,
            0o700
        );
        let java = dir.0.join("fake-java");
        let cases = [
            (format!("printf '%s' '{}' > \"$report\"", VALID_REPORT), None),
            ("exit 7".to_owned(), Some("Saxon exited")),
            ("exec sleep 10".to_owned(), Some("Saxon timed out")),
            ("dd if=/dev/zero of=\"$report\" bs=1 count=0 seek=16777217 2>/dev/null".to_owned(), Some("exceeds 16 MiB")),
            (format!("printf '%s' '{}' > \"$report\"; dd if=/dev/zero bs=1048576 count=17 1>&2 2>/dev/null", VALID_REPORT), Some("exceeds 16 MiB")),
        ];
        for (body, expected) in cases {
            let script = format!(
                r#"#!/bin/sh
for arg; do
    case "$arg" in
        -s:*) printf '%s' "${{arg#-s:}}" > "$0.source";;
        -o:*) report="${{arg#-o:}}";;
    esac
done
{body}
"#
            );
            fs::write(&java, script).unwrap();
            fs::set_permissions(&java, fs::Permissions::from_mode(0o700)).unwrap();
            let validator = SaxonValidator {
                java: java.clone(),
                classpath: "unused".into(),
                timeout: Duration::from_millis(500),
            };
            let result = validator
                .validate_en16931(include_bytes!("../../tests/golden/en16931/invoice.xml"));
            if let Some(expected) = expected {
                assert!(result.unwrap_err().to_string().contains(expected));
            } else {
                assert!(result.unwrap().is_complete_valid());
            }
            let source = PathBuf::from(fs::read_to_string(dir.0.join("fake-java.source")).unwrap());
            assert!(
                !source.parent().unwrap().exists(),
                "Temporary invoice directory leaked"
            );
        }
    }

    #[test]
    fn well_formed_cii_dtd_is_rejected_before_engine_start() {
        let xml = r#"<!DOCTYPE rsm:CrossIndustryInvoice [<!ENTITY y SYSTEM "file:///etc/passwd">]>
        <rsm:CrossIndustryInvoice xmlns:rsm="urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100"/>"#;
        // Demonstrate that this is well-formed CII, not merely malformed input.
        let parsed = roxmltree::Document::parse_with_options(
            xml,
            roxmltree::ParsingOptions {
                allow_dtd: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            parsed.root_element().tag_name().name(),
            "CrossIndustryInvoice"
        );
        let validator = SaxonValidator {
            java: "/nonexistent/zugferd-java".into(),
            classpath: "none".into(),
            timeout: Duration::from_secs(1),
        };
        let error = validator
            .validate_en16931(xml.as_bytes())
            .unwrap_err()
            .to_string();
        assert!(error.contains("DTD"), "{error}");
        assert!(!error.contains("Cannot start Saxon"));
    }

    #[test]
    #[ignore = "requires SAXON_CLASSPATH and Java"]
    fn saxon_real_engine_accepts_golden_rejects_xpath2_failure() {
        let validator = SaxonValidator {
            java: "java".into(),
            classpath: std::env::var_os("SAXON_CLASSPATH").expect("SAXON_CLASSPATH"),
            timeout: Duration::from_secs(30),
        };
        let golden = include_str!("../../tests/golden/en16931/invoice.xml");
        let good = validator.validate_en16931(golden.as_bytes()).unwrap();
        assert!(good.is_complete_valid(), "{:?}", good.issues);
        let bad = golden.replace("<ram:GrandTotalAmount>", "<ram:GrandTotalAmount>999");
        assert_ne!(bad, golden);
        let result = validator.validate_en16931(bad.as_bytes()).unwrap();
        assert!(result.is_complete());
        assert!(!result.valid);
        assert!(result
            .issues
            .iter()
            .any(|i| i.rule_id.as_deref() == Some("BR-CO-15")));
    }
}
