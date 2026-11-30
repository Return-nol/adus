//! Uji dengan codegraph sungguhan. Hanya jalan bila `ADUS_TEST_CODEGRAPH_BIN` menunjuk launcher:
//! `ADUS_TEST_CODEGRAPH_BIN=<path> cargo test -p adus-plugins --test runner_real -j 2 -- --ignored`

use std::path::{Path, PathBuf};
use std::process::Command;

use adus_plugins::codegraph::pin::CODEGRAPH_VERSION;
use adus_plugins::codegraph::{CODEGRAPH_INDEX_TIMEOUT, CodegraphBin};

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("create dir");
    for entry in std::fs::read_dir(from).expect("read dir") {
        let entry = entry.expect("entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("type").is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).expect("copy");
        }
    }
}

fn git(root: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(args)
        .current_dir(root)
        .status()
        .expect("run git");
    assert!(status.success(), "git {args:?}");
}

#[tokio::test]
#[ignore = "needs ADUS_TEST_CODEGRAPH_BIN"]
async fn indexes_and_queries_the_sample_repo() {
    let Some(bin) = std::env::var_os("ADUS_TEST_CODEGRAPH_BIN") else {
        panic!("set ADUS_TEST_CODEGRAPH_BIN to a codegraph launcher");
    };
    // Klon dan scratch berdampingan, bukan bersarang (codegraph menolak induk dari HOME).
    let sandbox = tempfile::tempdir().expect("tempdir");
    let root = sandbox.path().join("clone");
    let scratch = sandbox.path().join("scratch");
    std::fs::create_dir_all(&scratch).expect("scratch");
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sample-repo");
    copy_dir(&fixture, &root);
    git(&root, &["init", "-q"]);
    git(&root, &["add", "."]);
    git(&root, &["commit", "-q", "-m", "sample"]);

    let codegraph = CodegraphBin::probe(PathBuf::from(bin))
        .await
        .expect("probe");
    assert_eq!(codegraph.version, CODEGRAPH_VERSION);

    codegraph
        .index(&root, &scratch, CODEGRAPH_INDEX_TIMEOUT)
        .await
        .expect("index");

    let hits = codegraph
        .query(&root, &scratch, "Cache", 10)
        .await
        .expect("query");
    let cache = hits
        .iter()
        .find(|h| h.qualified_name == "Cache" && h.kind == "struct")
        .expect("struct Cache among hits");
    assert_eq!((cache.path.as_str(), cache.start_line), ("src/cache.rs", 4));
    assert!(hits.iter().all(|h| h.kind != "file" && h.kind != "import"));

    let callers = codegraph
        .callers(&root, &scratch, "normalize_key")
        .await
        .expect("callers");
    assert!(!callers.truncated);
    let mut names: Vec<&str> = callers.hits.iter().map(|c| c.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["insert", "lookup"]);

    let trait_callers = codegraph
        .callers(&root, &scratch, "Cache::fetch")
        .await
        .expect("callers");
    let names: Vec<(&str, &str)> = trait_callers
        .hits
        .iter()
        .map(|c| (c.name.as_str(), c.path.as_str()))
        .collect();
    assert_eq!(names, [("lookup", "src/report.rs")]);

    let unknown = codegraph
        .callers(&root, &scratch, "nosuchsymbol")
        .await
        .expect("unknown symbol");
    assert!(unknown.hits.is_empty() && !unknown.truncated);

    // Tidak ada hook git yang dipasang (CODEGRAPH_FORCE_WATCH).
    assert!(!root.join(".git/hooks/post-commit").exists());
}
