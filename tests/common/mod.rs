use serde_json::Value;
use std::{fs, io::Write, process::Command};

pub struct Fixture(tempfile::TempDir);

impl Fixture {
    #[allow(dead_code)]
    pub fn dir(&self) -> &std::path::Path {
        self.0.path()
    }

    pub fn new() -> Self {
        Self(tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap())
    }

    pub fn run(&self, args: &[&str]) -> Value {
        let out = Command::new(env!("CARGO_BIN_EXE_chm"))
            .current_dir(self.0.path())
            .args(["--state-dir", "state", "--json", "memory"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{:?}: {}",
            args.first(),
            String::from_utf8_lossy(&out.stderr)
        );
        let value: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(value["schema_version"], 1);
        value
    }

    pub fn register(&self, harness: &str) -> String {
        fs::create_dir(self.0.path().join(harness)).unwrap();
        let result = self.run(&[
            "root",
            "add",
            "--harness",
            harness,
            "--project",
            "demo",
            "--path",
            harness,
        ]);
        result["root"]["id"].as_str().unwrap().to_owned()
    }

    // Replace the directory entry as a plugin saving through a sibling file would.
    pub fn replace(&self, path: &str, data: &[u8]) {
        let dest = self.0.path().join(path);
        let mut tmp = tempfile::NamedTempFile::new_in(dest.parent().unwrap()).unwrap();
        tmp.write_all(data).unwrap();
        tmp.as_file().sync_all().unwrap();
        tmp.persist(dest).unwrap();
        self.expect_bytes(path, data);
    }

    pub fn expect_bytes(&self, path: &str, data: &[u8]) {
        assert_eq!(fs::read(self.0.path().join(path)).unwrap(), data);
    }
}
