//! Local, opt-in grading. Only inputs cross into the disposable interpreter.
//! Rust owns the frozen expected outputs, resource limits and final verdict.
use crate::*;
use serde::Deserialize;
use std::path::Path;
use tokio::io::AsyncReadExt;

const MAX_SOURCE: usize = 65536;
const MAX_REPLY: usize = 16384;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
enum Observation {
    #[serde(rename = "value")]
    Value(Value),
    #[serde(rename = "error")]
    Error((String, String)),
}

fn cases(task: &str) -> Result<Vec<Value>> {
    let mut suites: std::collections::HashMap<String, Vec<Value>> =
        serde_json::from_str(include_str!("grading.json"))?;
    suites.remove(task).context("Unknown grading task")
}

fn matches_case(task: &str, case: &Value, actual: Observation) -> bool {
    match actual {
        Observation::Value(v) => case.get("value").is_some_and(|expected| {
            expected == &v || (expected.is_number() && expected.as_f64() == v.as_f64())
        }),
        Observation::Error((kind, message)) => {
            case.get("error").is_some_and(|expected| match task {
                "wordy" => kind == "ValueError" && expected == &message,
                "bowling" => kind == "Exception" && !message.trim_matches('\n').is_empty(),
                _ => false,
            })
        }
    }
}

fn verdict(task: &str, cases: &[Value], data: &[u8]) -> Result<Value> {
    let observations: Vec<Observation> = serde_json::from_slice(data)?;
    ensure!(
        !cases.is_empty() && cases.len() == observations.len(),
        "Incomplete test results"
    );
    let failures: Vec<_> = cases
        .iter()
        .zip(observations)
        .filter_map(|(case, actual)| {
            (!matches_case(task, case, actual)).then(|| case["name"].clone())
        })
        .collect();
    Ok(
        json!({"passed":failures.is_empty(),"ran":cases.len(),"total":cases.len(),
        "failed":failures.len(),"skipped":0,"feedback":&failures[..failures.len().min(4)]}),
    )
}

#[cfg(target_os = "macos")]
mod isolated {
    use super::*;
    use std::{fs, process::Stdio};
    use tokio::process::Command;

    const POLICY: &str = r#"(version 1)(deny default)(import "system.sb")
        (allow sysctl-read)(allow file-read-metadata)
        (allow process-exec (literal (param "PYTHON")))
        (allow file-read* (subpath (param "RUNTIME")) (subpath (param "WORK")))
        (allow file-write-data (literal "/dev/null"))
        (deny network*)(deny process-fork)"#;

    // Generated probe code runs in the same untrusted process as the solution.
    // A failure preparing a game must never count as an expected final error.
    const PROBE: &str = r#"
import json, os, sys
out = os.dup(1)
with open(os.devnull,'w') as sink:
    os.dup2(sink.fileno(),1)
sys.path.insert(0,os.getcwd())
import solution
def observe(task, case):
    arg, extra = case
    if task == 'bowling':
        try:
            game = solution.BowlingGame()
            for pins in arg:
                game.roll(pins)
        except Exception:
            return {'value':None}
    try:
        if task == 'bowling':
            result = game.score() if extra is None else game.roll(extra)
        elif task == 'wordy':
            result = solution.answer(arg)
        else:
            result = solution.transpose(arg)
        return {'value':result if type(result) in (int,float,str) else None}
    except Exception as exc:
        if task == 'wordy' and type(exc) is ValueError and exc.args and type(exc.args[0]) is str:
            return {'error':['ValueError',exc.args[0]]}
        return {'error':['Exception',str(exc)[:256]]}
with open('inputs.json') as stream:
    rows = [observe(sys.argv[1],case) for case in json.load(stream)]
with os.fdopen(out,'w') as stream:
    json.dump(rows,stream,allow_nan=False)
"#;

    pub(super) async fn execute(
        resources: &Path,
        task: &str,
        cases: &[Value],
        source: &str,
    ) -> Result<Vec<u8>> {
        let runtime = resources.join("local-engine/python");
        let python = runtime.join("bin/python3.12");
        ensure!(
            python.is_file() && python.canonicalize()? == python,
            "Grading extension unavailable"
        );
        let temp = tempfile::Builder::new()
            .permissions({
                use std::os::unix::fs::PermissionsExt;
                fs::Permissions::from_mode(0o700)
            })
            .tempdir()?;
        let work = temp.path().canonicalize()?;
        let inputs: Vec<_> = cases
            .iter()
            .map(|case| (&case["input"], &case["extra"]))
            .collect();
        fs::write(work.join("inputs.json"), serde_json::to_vec(&inputs)?)?;
        fs::write(work.join("solution.py"), source)?;
        let mut cmd = Command::new("/usr/bin/sandbox-exec");
        for (key, path) in [("PYTHON", &python), ("RUNTIME", &runtime), ("WORK", &work)] {
            cmd.arg("-D").arg(format!(
                "{key}={}",
                path.to_str().context("Invalid runtime path")?
            ));
        }
        cmd.arg("-p")
            .arg(POLICY)
            .arg(python)
            .args(["-I", "-S", "-B", "-c", PROBE, task])
            .current_dir(&work)
            .env_clear()
            .env("LC_ALL", "C")
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped())
            .kill_on_drop(true);
        // Only async-signal-safe syscalls in the forked process.
        unsafe {
            cmd.pre_exec(|| {
                for (kind, soft, hard) in [(libc::RLIMIT_CPU, 3, 4), (libc::RLIMIT_FSIZE, 0, 0)] {
                    if libc::setrlimit(
                        kind,
                        &libc::rlimit {
                            rlim_cur: soft,
                            rlim_max: hard,
                        },
                    ) != 0
                    {
                        return Err(std::io::Error::last_os_error());
                    }
                }
                Ok(())
            });
        }
        let mut child = cmd.spawn()?;
        let pid = child.id().context("Missing grading child")?;
        let mut pipe = child.stdout.take().unwrap().take(MAX_REPLY as u64 + 1);
        let monitor = async {
            // A process can exit between wait and a sample. Give the pipe
            // one interval to drain, but never run unmonitored indefinitely.
            let mut missed = false;
            loop {
                tokio::time::sleep(Duration::from_millis(100)).await;
                match engine::resident(pid) {
                    Some(n) if n > 384 * 1024 * 1024 => break "Grading memory limit",
                    Some(_) => missed = false,
                    None if missed => break "Grading memory reading unavailable",
                    None => missed = true,
                }
            }
        };
        let result = tokio::select! {
            result=async {
                let mut bytes=Vec::new();
                pipe.read_to_end(&mut bytes).await?;
                ensure!(bytes.len()<=MAX_REPLY,"Grading output limit");
                ensure!(child.wait().await?.success(),"Grading process failed");
                Ok(bytes)
            }=>result,
            _=tokio::time::sleep(Duration::from_secs(6))=>Err(anyhow::anyhow!("Grading time limit")),
            reason=monitor=>Err(anyhow::anyhow!(reason)),
        };
        if result.is_err() && child.try_wait()?.is_none() {
            child.kill().await?;
        }
        result
    }
}

pub async fn run(task: &str) -> Result<()> {
    let cases = cases(task)?;
    let mut source = String::new();
    tokio::io::stdin()
        .take(MAX_SOURCE as u64 + 1)
        .read_to_string(&mut source)
        .await?;
    ensure!(
        !source.trim().is_empty() && source.len() <= MAX_SOURCE,
        "Invalid solution size"
    );
    let file = host_path()?;
    let root = file.parent().context("Missing resources")?;
    let result = grade(root, task, &cases, &source).await?;
    println!("{result}");
    Ok(())
}

async fn grade(root: &Path, task: &str, cases: &[Value], source: &str) -> Result<Value> {
    #[cfg(target_os = "macos")]
    let bytes = isolated::execute(root, task, cases, source).await?;
    #[cfg(not(target_os = "macos"))]
    let bytes = unsupported(root, task, cases, source)?;
    ensure!(bytes.len() <= MAX_REPLY, "Grading output limit");
    verdict(task, cases, &bytes)
}

#[cfg(not(target_os = "macos"))]
fn unsupported(_: &Path, _: &str, _: &[Value], _: &str) -> Result<Vec<u8>> {
    anyhow::bail!("Code grading requires macOS")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn require_full_observations_never_accept_reported_verdicts() {
        let suite = cases("transpose").unwrap();
        assert_eq!(suite.len(), 12);
        assert_eq!(cases("wordy").unwrap().len(), 25);
        assert_eq!(cases("bowling").unwrap().len(), 31);
        assert!(cases("../transpose").is_err());
        for bytes in [
            r#"{"passed":true,"ran":12}"#,
            r#"[{"value":""}]"#,
            r#"[]"#,
            r#"[{"value":1,"value":2}]"#,
        ] {
            assert!(verdict("transpose", &suite, bytes.as_bytes()).is_err());
        }
        let mut responses: Vec<_> = suite
            .iter()
            .map(|row| json!({"value":row["value"]}))
            .collect();
        let score = |rows: &[Value]| {
            verdict("transpose", &suite, &serde_json::to_vec(rows).unwrap()).unwrap()
        };
        assert_eq!(score(&responses)["passed"], true);
        responses[0] = json!({"value":"private candidate output"});
        let wrong = score(&responses);
        assert_eq!(wrong["passed"], false);
        assert_eq!(wrong["failed"], 1);
        assert!(!wrong.to_string().contains("private candidate output"));
    }

    #[test]
    fn error_type_and_message_must_match_the_exercise() {
        let case = json!({"error":"syntax error"});
        let error = |kind: &str, message: &str| Observation::Error((kind.into(), message.into()));
        assert!(matches_case(
            "wordy",
            &case,
            error("ValueError", "syntax error")
        ));
        assert!(!matches_case(
            "wordy",
            &case,
            error("Exception", "syntax error")
        ));
        assert!(!matches_case(
            "wordy",
            &case,
            error("ValueError", "unknown operation")
        ));
        assert!(!matches_case("bowling", &case, error("Exception", "")));
        assert!(!matches_case(
            "bowling",
            &case,
            Observation::Value(Value::Null)
        ));
        assert!(matches_case(
            "wordy",
            &json!({"value":3}),
            Observation::Value(json!(3.0))
        ));
    }
}
