//! Menjalankan CLI codegraph dengan environment bersih (spec Appendix A.2/A.5/A.6).
//!
//! Tiap panggilan: environment dikosongkan lalu diisi `child_env`, stdin null, `kill_on_drop`,
//! stdout dibatasi 4 MiB, dan seluruhnya dibatasi waktu. Di Unix proses jadi pemimpin grup
//! sendiri dan grupnya dibunuh saat panggilan berakhir.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

use super::json::{CallersResult, SymbolHit, check_status, parse_callers, parse_query};

pub const SMOKE_TIMEOUT: Duration = Duration::from_secs(10);
pub const CODEGRAPH_INDEX_TIMEOUT: Duration = Duration::from_secs(300);
pub const CODEGRAPH_COMMAND_TIMEOUT: Duration = Duration::from_secs(20);

const STDOUT_MAX_BYTES: usize = 4 * 1024 * 1024;
/// Stderr yang disimpan; sisanya dibuang supaya pipe tidak penuh dan memblokir child.
const STDERR_KEEP_BYTES: u64 = 8 * 1024;
const STDERR_EXCERPT_CHARS: usize = 500;
const MAX_VERSION_CHARS: usize = 64;

/// Pesan error aman untuk operator: tanpa isi environment; stderr hanya ada di `Failed`.
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error("failed to start codegraph: {0}")]
    Spawn(String),
    #[error("codegraph timed out")]
    TimedOut,
    #[error("codegraph failed (exit {code:?}): {stderr_excerpt}")]
    Failed {
        code: Option<i32>,
        stderr_excerpt: String,
    },
    #[error("unexpected codegraph output: {0}")]
    Parse(String),
}

/// Launcher codegraph yang sudah lolos smoke test.
#[derive(Debug, Clone)]
pub struct CodegraphBin {
    pub program: PathBuf,
    pub version: String,
}

/// Potong ke `max_chars` karakter dan buang karakter kontrol selain newline/tab.
pub(super) fn clip(text: &str, max_chars: usize) -> String {
    let cleaned: String = text
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect();
    cleaned.trim().chars().take(max_chars).collect()
}

fn spawn_err(err: &std::io::Error) -> RunError {
    RunError::Spawn(format!("{:?}", err.kind()))
}

/// Environment anak: hanya yang ada di daftar ini. `scratch` harus di luar clone karena codegraph
/// menolak mengindeks induk dari `HOME` (A.2).
pub(crate) fn child_env(scratch: &Path) -> Vec<(OsString, OsString)> {
    let mut env: Vec<(OsString, OsString)> = Vec::new();
    // PATH diteruskan supaya `git` ditemukan; SYSTEMROOT/WINDIR dibutuhkan Windows.
    for name in ["PATH", "SYSTEMROOT", "WINDIR"] {
        let forwarded = cfg!(windows) || name == "PATH";
        if let (true, Some(value)) = (forwarded, std::env::var_os(name)) {
            env.push((name.into(), value));
        }
    }
    let scratch_vars = [
        "HOME",
        "USERPROFILE",
        "XDG_CONFIG_HOME",
        "XDG_CACHE_HOME",
        "XDG_DATA_HOME",
        "XDG_STATE_HOME",
        "TEMP",
        "TMP",
    ];
    env.extend(
        scratch_vars
            .iter()
            .map(|n| (OsString::from(n), scratch.into())),
    );
    if cfg!(windows) {
        env.push(("APPDATA".into(), scratch.into()));
        env.push(("LOCALAPPDATA".into(), scratch.into()));
    }
    // A.6. CODEGRAPH_NO_WATCH sengaja tidak diset: ia membuat `init` memasang git hook.
    let fixed = [
        ("CODEGRAPH_TELEMETRY", "0"),
        ("DO_NOT_TRACK", "1"),
        ("CODEGRAPH_NO_DAEMON", "1"),
        ("CODEGRAPH_NO_UPDATE_CHECK", "1"),
        ("CODEGRAPH_FORCE_WATCH", "1"),
        ("CODEGRAPH_NO_WATCHDOG", "1"),
        ("CODEGRAPH_DIR", ".codegraph"),
        ("CODEGRAPH_ASCII", "1"),
        ("NO_COLOR", "1"),
    ];
    env.extend(
        fixed
            .iter()
            .map(|(k, v)| (OsString::from(k), OsString::from(v))),
    );
    env
}

// Argv: opsi dulu, lalu `--`, lalu nama, supaya nama berawalan `-` tidak terbaca sebagai opsi.
// Tidak pernah menjalankan codegraph tanpa subcommand (itu memulai installer interaktif).

fn version_args() -> Vec<OsString> {
    vec!["version".into()]
}

fn init_args(root: &Path) -> Vec<OsString> {
    vec!["init".into(), "-y".into(), root.into()]
}

fn status_args(root: &Path) -> Vec<OsString> {
    vec!["status".into(), "--json".into(), root.into()]
}

fn query_args(root: &Path, name: &str, limit: usize) -> Vec<OsString> {
    vec![
        "query".into(),
        "--json".into(),
        "--limit".into(),
        limit.to_string().into(),
        "-p".into(),
        root.into(),
        "--".into(),
        name.into(),
    ]
}

fn callers_args(root: &Path, name: &str) -> Vec<OsString> {
    vec![
        "callers".into(),
        "--json".into(),
        "-p".into(),
        root.into(),
        "--".into(),
        name.into(),
    ]
}

/// Membunuh seluruh grup proses saat dilepas, termasuk cucu yang ditinggal child.
#[cfg(unix)]
struct ProcessGroupGuard(Option<u32>);

#[cfg(unix)]
impl Drop for ProcessGroupGuard {
    fn drop(&mut self) {
        let pid = self
            .0
            .and_then(|pid| i32::try_from(pid).ok())
            .and_then(rustix::process::Pid::from_raw);
        if let Some(pid) = pid {
            // Grup yang sudah kosong menghasilkan ESRCH; itu bukan masalah.
            let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
        }
    }
}

async fn read_stdout<R: AsyncRead + Unpin>(reader: R, cap: usize) -> Result<Vec<u8>, RunError> {
    let mut buf = Vec::new();
    reader
        .take(cap as u64 + 1)
        .read_to_end(&mut buf)
        .await
        .map_err(|e| spawn_err(&e))?;
    if buf.len() > cap {
        return Err(RunError::Parse("output is too large".to_string()));
    }
    Ok(buf)
}

async fn read_stderr<R: AsyncRead + Unpin>(mut reader: R) -> Result<Vec<u8>, RunError> {
    let mut buf = Vec::new();
    (&mut reader)
        .take(STDERR_KEEP_BYTES)
        .read_to_end(&mut buf)
        .await
        .map_err(|e| spawn_err(&e))?;
    tokio::io::copy(&mut reader, &mut tokio::io::sink())
        .await
        .map_err(|e| spawn_err(&e))?;
    Ok(buf)
}

/// Jalankan satu perintah; stdout bila exit 0, selain itu `Failed` dengan potongan stderr.
async fn run(
    program: &Path,
    args: &[OsString],
    cwd: &Path,
    scratch: &Path,
    timeout: Duration,
) -> Result<String, RunError> {
    run_capped(program, args, cwd, scratch, timeout, STDOUT_MAX_BYTES).await
}

async fn run_capped(
    program: &Path,
    args: &[OsString],
    cwd: &Path,
    scratch: &Path,
    timeout: Duration,
    stdout_cap: usize,
) -> Result<String, RunError> {
    let mut command = Command::new(program);
    command
        .args(args)
        .env_clear()
        .envs(child_env(scratch))
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);

    let mut child = command.spawn().map_err(|e| spawn_err(&e))?;
    // Dideklarasikan setelah `child`, jadi dilepas lebih dulu saat fungsi berakhir.
    #[cfg(unix)]
    let _group = ProcessGroupGuard(child.id());
    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(RunError::Spawn("missing output pipes".to_string()));
    };

    let work = async {
        tokio::try_join!(
            read_stdout(stdout, stdout_cap),
            read_stderr(stderr),
            async { child.wait().await.map_err(|e| spawn_err(&e)) }
        )
    };
    let (stdout, stderr, status) = tokio::time::timeout(timeout, work)
        .await
        .map_err(|_| RunError::TimedOut)??;

    if !status.success() {
        return Err(RunError::Failed {
            code: status.code(),
            stderr_excerpt: clip(&String::from_utf8_lossy(&stderr), STDERR_EXCERPT_CHARS),
        });
    }
    String::from_utf8(stdout).map_err(|_| RunError::Parse("output is not valid UTF-8".to_string()))
}

/// Versi dari `codegraph version`: satu token pendek tanpa spasi.
fn parse_version(stdout: &str) -> Result<String, RunError> {
    let version = stdout.trim();
    let valid = !version.is_empty()
        && version.chars().count() <= MAX_VERSION_CHARS
        && version.chars().all(|c| c.is_ascii_graphic());
    if valid {
        Ok(version.to_string())
    } else {
        Err(RunError::Parse("unexpected version output".to_string()))
    }
}

/// Menghapus `<root>/.codegraph` bila ada (direktori, tautan, atau file); tidak ada = sukses.
async fn clear_stale_index(root: &Path) -> Result<(), RunError> {
    let target = root.join(".codegraph");
    tokio::task::spawn_blocking(move || match std::fs::symlink_metadata(&target) {
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(&target),
        Ok(_) => std::fs::remove_file(&target),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    })
    .await
    .map_err(|_| RunError::Spawn("worker task failed".to_string()))?
    .map_err(|err| RunError::Failed {
        code: None,
        stderr_excerpt: format!("cannot clear the existing index: {:?}", err.kind()),
    })
}

impl CodegraphBin {
    /// Smoke test: jalankan `version` di direktori sementara dan baca versinya.
    pub async fn probe(program: PathBuf) -> Result<CodegraphBin, RunError> {
        let scratch = tokio::task::spawn_blocking(tempfile::tempdir)
            .await
            .map_err(|_| RunError::Spawn("worker task failed".to_string()))?
            .map_err(|e| spawn_err(&e))?;
        let stdout = run(
            &program,
            &version_args(),
            scratch.path(),
            scratch.path(),
            SMOKE_TIMEOUT,
        )
        .await?;
        Ok(CodegraphBin {
            version: parse_version(&stdout)?,
            program,
        })
    }

    /// `init -y <root>` lalu `status --json <root>`; sukses hanya bila indeks `complete`.
    /// `init` keluar 0 walau tak menemukan file, jadi statusnya selalu dicek.
    pub async fn index(
        &self,
        root: &Path,
        scratch: &Path,
        timeout: Duration,
    ) -> Result<(), RunError> {
        let started = Instant::now();
        // Indeks yang ikut ter-commit di repositori tidak boleh dipakai apa adanya: `init` akan
        // menjawab "Already initialized" dan kita menanyai isi yang tidak kita bangun.
        clear_stale_index(root).await?;
        // Stdout `init` adalah teks progres untuk manusia; dibuang.
        run(&self.program, &init_args(root), root, scratch, timeout).await?;
        let remaining = timeout
            .saturating_sub(started.elapsed())
            .min(CODEGRAPH_COMMAND_TIMEOUT);
        let status = run(&self.program, &status_args(root), root, scratch, remaining).await?;
        check_status(&status)
    }

    /// Definisi simbol sesuai urutan codegraph (node `file`/`import` dibuang). Tanpa reorder dan clamp.
    pub async fn query(
        &self,
        root: &Path,
        scratch: &Path,
        name: &str,
        limit: usize,
    ) -> Result<Vec<SymbolHit>, RunError> {
        let args = query_args(root, name, limit);
        let stdout = run(
            &self.program,
            &args,
            root,
            scratch,
            CODEGRAPH_COMMAND_TIMEOUT,
        )
        .await?;
        parse_query(&stdout)
    }

    /// Pemanggil nyata sebuah simbol dan penanda terpotong dari codegraph; simbol tak dikenal
    /// memberi hasil kosong.
    pub async fn callers(
        &self,
        root: &Path,
        scratch: &Path,
        name: &str,
    ) -> Result<CallersResult, RunError> {
        let args = callers_args(root, name);
        let stdout = run(
            &self.program,
            &args,
            root,
            scratch,
            CODEGRAPH_COMMAND_TIMEOUT,
        )
        .await?;
        parse_callers(&stdout)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn last_two(args: &[OsString]) -> Vec<String> {
        args[args.len() - 2..]
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn name_goes_after_double_dash() {
        let root = Path::new("/r");
        let query = query_args(root, "-x", 5);
        assert_eq!(query[0], "query");
        assert_eq!(last_two(&query), ["--", "-x"]);
        let callers = callers_args(root, "-x");
        assert_eq!(callers[0], "callers");
        assert_eq!(last_two(&callers), ["--", "-x"]);
    }

    #[tokio::test]
    async fn clear_stale_index_removes_a_committed_index_and_tolerates_none() {
        let dir = tempfile::tempdir().expect("tempdir");
        clear_stale_index(dir.path())
            .await
            .expect("nothing to clear");

        let index = dir.path().join(".codegraph");
        std::fs::create_dir_all(index.join("sub")).expect("mkdir");
        std::fs::write(index.join("codegraph.db"), b"x").expect("write");
        clear_stale_index(dir.path()).await.expect("clear dir");
        assert!(!index.exists());

        std::fs::write(&index, b"a file named like the index").expect("write");
        clear_stale_index(dir.path()).await.expect("clear file");
        assert!(!index.exists());
    }

    #[test]
    fn child_env_is_cleared() {
        let scratch = Path::new("/scratch");
        let env = child_env(scratch);
        let names: BTreeSet<String> = env
            .iter()
            .map(|(k, _)| k.to_string_lossy().into_owned())
            .collect();
        let mut expected: BTreeSet<String> = [
            "HOME",
            "USERPROFILE",
            "XDG_CONFIG_HOME",
            "XDG_CACHE_HOME",
            "XDG_DATA_HOME",
            "XDG_STATE_HOME",
            "TEMP",
            "TMP",
            "CODEGRAPH_TELEMETRY",
            "DO_NOT_TRACK",
            "CODEGRAPH_NO_DAEMON",
            "CODEGRAPH_NO_UPDATE_CHECK",
            "CODEGRAPH_FORCE_WATCH",
            "CODEGRAPH_NO_WATCHDOG",
            "CODEGRAPH_DIR",
            "CODEGRAPH_ASCII",
            "NO_COLOR",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let mut forwarded = vec!["PATH"];
        if cfg!(windows) {
            forwarded.extend(["SYSTEMROOT", "WINDIR", "APPDATA", "LOCALAPPDATA"]);
        }
        for name in forwarded {
            // Variabel yang diteruskan dari proses ini hanya ada bila proses ini punya; yang lain wajib ada.
            if matches!(name, "APPDATA" | "LOCALAPPDATA") || std::env::var_os(name).is_some() {
                expected.insert(name.to_string());
            }
        }
        assert_eq!(names, expected);

        let get = |key: &str| env.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
        assert_eq!(get("HOME"), Some(scratch.as_os_str().to_owned()));
        assert_eq!(get("CODEGRAPH_TELEMETRY"), Some("0".into()));
        assert_eq!(get("DO_NOT_TRACK"), Some("1".into()));
        assert_eq!(get("CODEGRAPH_NO_WATCH"), None);
    }

    #[test]
    fn clip_limits_chars_and_drops_control_characters() {
        assert_eq!(clip("  ab\x1b[0mcd\n", 4), "ab[0");
        assert_eq!(clip("\u{e9}\u{e9}\u{e9}", 2), "\u{e9}\u{e9}");
    }

    #[test]
    fn version_must_be_one_short_token() {
        assert_eq!(parse_version("1.6.7\n").expect("ok"), "1.6.7");
        for bad in ["", "  \n", "1.6 7", &"9".repeat(65), "v\u{e9}"] {
            assert!(
                matches!(parse_version(bad), Err(RunError::Parse(_))),
                "{bad:?}"
            );
        }
    }

    // Skrip kecil lintas platform untuk menguji `run`; `sh` di Unix, `cmd` di Windows.
    fn shell(unix: &str, windows: &str) -> (PathBuf, Vec<OsString>) {
        if cfg!(windows) {
            ("cmd".into(), vec!["/C".into(), windows.into()])
        } else {
            ("sh".into(), vec!["-c".into(), unix.into()])
        }
    }

    async fn run_shell(
        unix: &str,
        windows: &str,
        timeout: Duration,
        cap: usize,
    ) -> Result<String, RunError> {
        let dir = tempfile::tempdir().expect("tempdir");
        let (program, args) = shell(unix, windows);
        run_capped(&program, &args, dir.path(), dir.path(), timeout, cap).await
    }

    #[tokio::test]
    async fn run_returns_stdout_on_success() {
        let out = run_shell("echo hello", "echo hello", Duration::from_secs(20), 1024).await;
        assert_eq!(out.expect("ok").trim(), "hello");
    }

    #[tokio::test]
    async fn run_runs_with_cleared_environment() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (program, args) = shell("env", "set");
        let out = run(
            &program,
            &args,
            dir.path(),
            dir.path(),
            Duration::from_secs(20),
        )
        .await
        .expect("ok");
        assert!(out.contains("CODEGRAPH_TELEMETRY=0"));
        // Cargo mengisi variabel ini di proses test; anak tidak boleh mewarisinya.
        assert!(!out.contains("CARGO_MANIFEST_DIR"));
    }

    #[tokio::test]
    async fn run_reports_exit_code_and_clipped_stderr() {
        let long = "e".repeat(600);
        let err = run_shell(
            &format!("echo {long} >&2; exit 3"),
            &format!("echo {long} 1>&2 & exit 3"),
            Duration::from_secs(20),
            1024,
        )
        .await
        .expect_err("fails");
        match err {
            RunError::Failed {
                code,
                stderr_excerpt,
            } => {
                assert_eq!(code, Some(3));
                assert_eq!(stderr_excerpt.chars().count(), STDERR_EXCERPT_CHARS);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[tokio::test]
    async fn run_times_out() {
        // Langsung tanpa shell: di Windows, membunuh `cmd` tidak membunuh anaknya.
        let (program, args): (&str, &[&str]) = if cfg!(windows) {
            ("ping", &["-n", "6", "127.0.0.1"])
        } else {
            ("sleep", &["5"])
        };
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        let dir = tempfile::tempdir().expect("tempdir");
        let started = Instant::now();
        let err = run_capped(
            Path::new(program),
            &args,
            dir.path(),
            dir.path(),
            Duration::from_millis(300),
            1024,
        )
        .await
        .expect_err("times out");
        assert!(matches!(err, RunError::TimedOut));
        assert!(started.elapsed() < Duration::from_secs(4));
    }

    #[tokio::test]
    async fn run_rejects_oversized_stdout() {
        let err = run_shell("echo hello", "echo hello", Duration::from_secs(20), 3)
            .await
            .expect_err("too large");
        assert!(matches!(err, RunError::Parse(_)));
    }

    #[tokio::test]
    async fn probe_reports_missing_program() {
        let err = CodegraphBin::probe(PathBuf::from("adus-no-such-codegraph-binary"))
            .await
            .expect_err("missing");
        assert!(matches!(err, RunError::Spawn(_)));
        assert!(err.to_string().chars().count() <= 200);
    }
}
