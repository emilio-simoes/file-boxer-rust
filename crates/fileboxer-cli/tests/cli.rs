//! Tests of the command line, which run the real program.

use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

use serde_json::Value;
use tempfile::TempDir;

struct Fixture(TempDir);

struct Output {
    code: i32,
    text: String,
    error: String,
}

impl Fixture {
    /// A folder with a disk.
    fn new() -> Self {
        let fixture = Self(tempfile::tempdir().unwrap());
        fixture.ok(&["create", "d.fbox", "--owner", "me"]);
        fixture
    }

    fn path(&self) -> &Path {
        self.0.path()
    }

    fn run_with(&self, arguments: &[&str], password: Option<&str>, input: &[u8]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_fbox"));
        command.args(arguments).current_dir(self.path()).env_remove("FILEBOXER_PASSWORD");
        if let Some(password) = password {
            command.env("FILEBOXER_PASSWORD", password);
        }
        let mut process = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        // The program may end without reading everything.
        let _ = process.stdin.take().unwrap().write_all(input);
        let output = process.wait_with_output().unwrap();
        Output {
            code: output.status.code().unwrap(),
            text: String::from_utf8(output.stdout).unwrap(),
            error: String::from_utf8(output.stderr).unwrap(),
        }
    }

    fn run(&self, arguments: &[&str]) -> Output {
        self.run_with(arguments, None, b"")
    }

    fn ok(&self, arguments: &[&str]) -> String {
        let output = self.run(arguments);
        assert_eq!(output.code, 0, "{arguments:?}: {}", output.error);
        output.text
    }

    fn json(&self, arguments: &[&str]) -> Value {
        serde_json::from_str(&self.ok(&[arguments, &["--json"]].concat())).unwrap()
    }

    fn put(&self, path: &str, content: &str) {
        assert_eq!(self.run_with(&["put", "d.fbox", path], None, content.as_bytes()).code, 0);
    }

    fn write(&self, name: &str, content: &str) {
        fs::write(self.path().join(name), content).unwrap();
    }

    #[track_caller]
    fn fails(&self, arguments: &[&str], code: i32, message: &str) {
        let output = self.run(arguments);
        assert_eq!(output.code, code, "{arguments:?}: {}", output.error);
        assert!(output.error.contains(message), "{arguments:?}: {}", output.error);
        assert_eq!(output.text, "");
    }
}

#[test]
fn disks_are_created_and_changed() {
    let fixture = Fixture::new();
    let created = fixture.json(&["create", "e.fbox", "-l", "Label", "--cluster-size", "large", "-c", "BROTLI"]);
    assert_eq!(created["label"], "Label");
    assert_eq!(created["clusterSize"], "large");
    assert_eq!(created["compression"], "brotli");
    assert_eq!(fixture.ok(&["label", "d.fbox", "Other"]), "The label is now 'Other'.\n");
    assert_eq!(fixture.ok(&["resize", "d.fbox", "1.5MB"]), "The maximum size is now 1.5 MB.\n");
    assert_eq!(fixture.ok(&["label", "d.fbox", "Quiet", "-q"]), "");
    let information = fixture.ok(&["info", "d.fbox"]);
    assert!(information.starts_with("Label:         Quiet\nOwner:         me\n"), "{information}");
    fixture.fails(&["create", "d.fbox"], 4, "already exists");
    fixture.fails(&["create", "f.fbox", "--max-size", "1KB"], 2, "cannot be less than 64 KB");
    fixture.fails(&["resize", "d.fbox", "big"], 2, "'big' is not a valid size");
}

#[test]
fn passwords_have_several_sources() {
    let fixture = Fixture::new();
    fixture.write("password", "secret\r\nignored");
    fixture.write("new", "other");
    let ls = ["ls", "e.fbox"];
    fixture.fails(&["create", "e.fbox", "-e", "Aes256Gcm"], 5, "needs a password");
    fixture.ok(&["create", "e.fbox", "-e", "Aes256Gcm", "--password-file", "password"]);
    assert_eq!(fixture.run(&["ls", "e.fbox", "-p", "secret"]).code, 0);
    assert_eq!(fixture.run_with(&ls, Some("secret"), b"").code, 0);
    assert_eq!(fixture.run_with(&["ls", "e.fbox", "--password-stdin"], None, b"secret\n").code, 0);
    assert_eq!(fixture.run_with(&ls, Some("wrong"), b"").code, 5);
    assert_eq!(fixture.run(&ls).code, 5);
    fixture.fails(&["ls", "e.fbox", "-p", "a", "--password-stdin"], 2, "Use only one of");
    fixture.fails(&["-p", "a", "ls", "e.fbox", "--password-file", "password"], 2, "Use only one of");
    fixture.fails(&["put", "e.fbox", "/a", "--password-stdin"], 2, "standard input");

    fixture.ok(&["password", "e.fbox", "-p", "secret", "--new-password-file", "new"]);
    assert_eq!(fixture.run(&["ls", "e.fbox", "-p", "secret"]).code, 5);
    assert_eq!(fixture.run(&["ls", "e.fbox", "-p", "other"]).code, 0);
    fixture.fails(&["password", "d.fbox"], 1, "not encrypted");
    assert_eq!(fixture.json(&["info", "e.fbox", "--header"])["encryption"], "aes256Gcm");
}

#[test]
fn entries_are_listed() {
    let fixture = Fixture::new();
    fixture.put("/b/file", "text");
    fixture.put("/a", "");
    fixture.put("/hidden", "");
    fixture.ok(&["attrib", "d.fbox", "/hidden", "--hidden"]);
    assert_eq!(fixture.ok(&["ls", "d.fbox"]), "b/\na\n");
    assert_eq!(fixture.ok(&["list", "d.fbox", "-r", "-a"]), "/a\n/b/\n/b/file\n/hidden\n");
    assert_eq!(fixture.ok(&["tree", "d.fbox"]), "/\n├── b/\n│   └── file\n└── a\n");
    let line = fixture.ok(&["ls", "d.fbox", "/b", "-l"]);
    assert!(line.starts_with("---         4 B  20") && line.ends_with("  file\n"), "{line}");
    assert_eq!(fixture.json(&["stat", "d.fbox", "/"])["contents"]["files"], 3);
    assert_eq!(fixture.json(&["stat", "d.fbox", "/b/file"])["entry"]["length"], 4);
    fixture.fails(&["ls", "d.fbox", "/missing"], 3, "/missing");
    fixture.fails(&["ls", "missing.fbox"], 3, "missing.fbox");
    fixture.fails(&["tree", "d.fbox", "/a"], 3, "/a");
    fixture.fails(&["ls", "d.fbox", "/../a"], 2, "is not a valid path");
}

#[test]
fn entries_are_changed() {
    let fixture = Fixture::new();
    assert_eq!(fixture.ok(&["mkdir", "d.fbox", "/a/b", "/c"]), "Created 2 entries.\n");
    fixture.put("/file", "text");
    assert_eq!(fixture.ok(&["cp", "d.fbox", "/file", "/a"]), "Copied /file to /a.\n");
    assert_eq!(fixture.ok(&["mv", "d.fbox", "/file", "/c", "/a/b"]), "Moved 2 entries to /a/b.\n");
    assert_eq!(fixture.ok(&["rename", "d.fbox", "/a/file", "new name"]), "Renamed /a/file to new name.\n");
    assert_eq!(fixture.ok(&["cat", "d.fbox", "/a/b/file"]), "text");
    fixture.fails(&["mv", "d.fbox", "/a/b", "/a", "/missing"], 3, "/missing");
    fixture.fails(&["mv", "d.fbox", "/a"], 2, "required");
    fixture.fails(&["rm", "d.fbox", "/a"], 1, "not empty");
    fixture.ok(&["attrib", "d.fbox", "/a/b/file", "--read-only", "true"]);
    fixture.fails(&["rm", "d.fbox", "/a", "-r"], 4, "read-only");
    fixture.fails(&["attrib", "d.fbox", "/a"], 2, "--hidden");
    // Either everything is removed or nothing is.
    fixture.fails(&["rm", "d.fbox", "/a", "/missing", "-r", "-f"], 3, "/missing");
    assert_eq!(fixture.ok(&["rm", "d.fbox", "/a", "-rf"]), "Removed /a.\n");
    assert_eq!(fixture.ok(&["ls", "d.fbox"]), "");
}

#[test]
fn files_go_in_and_out() {
    let fixture = Fixture::new();
    fs::create_dir(fixture.path().join("folder")).unwrap();
    fixture.write("folder/file", "text");
    assert_eq!(fixture.ok(&["add", "d.fbox", "folder", "-t", "/x"]), "Added /x/folder.\n");
    fixture.fails(&["add", "d.fbox", "folder", "--to", "/x"], 4, "already exists");
    fixture.ok(&["add", "d.fbox", "folder", "--to", "/x", "--overwrite"]);
    fixture.ok(&["extract", "d.fbox", "-o", "out"]);
    assert_eq!(fs::read(fixture.path().join("out/x/folder/file")).unwrap(), b"text");
    fixture.fails(&["extract", "d.fbox", "/x/folder/file", "-o", "out/x/folder"], 4, "already exists");
    fixture.fails(&["extract", "d.fbox", "/missing"], 3, "/missing");
    fixture.fails(&["add", "d.fbox", "missing"], 3, "missing");
}

#[test]
fn files_are_found() {
    let fixture = Fixture::new();
    fixture.put("/photos/a.jpg", "12345");
    fixture.put("/photos/B.JPG", "1");
    let find = |arguments: &[&str]| fixture.ok(&[&["find", "d.fbox"], arguments].concat());
    assert_eq!(find(&["*.jpg"]), "/photos/a.jpg\n/photos/B.JPG\n");
    assert_eq!(find(&["*.jpg", "--case-sensitive"]), "/photos/a.jpg\n");
    assert_eq!(find(&["^b", "-m", "regex"]), "/photos/B.JPG\n");
    assert_eq!(find(&["-t", "directory"]), "/photos\n");
    assert_eq!(find(&["--min-size", "2b"]), "/photos/a.jpg\n");
    assert_eq!(find(&["-i", "/photos", "--max-size", "2", "--limit", "1"]), "/photos/B.JPG\n");
    assert_eq!(find(&["--modified-until", "2001-12-31"]), "");
    assert_eq!(find(&["--created-since", "2001-12-31", "--no-recursion"]), "/photos\n");
    fixture.fails(&["find", "d.fbox", "--created-since", "31/12/2001"], 2, "is not a valid date");
}

#[test]
fn the_recycle_bin_can_be_managed() {
    let fixture = Fixture::new();
    for name in ["/a", "/b", "/c"] {
        fixture.put(name, "1");
        fixture.ok(&["rm", "d.fbox", name, "--recycle"]);
    }
    let items = fixture.json(&["recycle-bin", "list", "d.fbox"]);
    assert_eq!(items[0]["originalPath"], "/c");
    let id = |index: usize| items[index]["id"].as_str().unwrap().to_owned();
    fixture.fails(&["recycle-bin", "restore", "d.fbox", &id(0), &id(1), "--to", "/x"], 2, "Only one entry");
    assert_eq!(fixture.ok(&["recycle-bin", "restore", "d.fbox", &id(0), "-t", "/x"]), "Restored /x.\n");
    assert_eq!(fixture.ok(&["recycle-bin", "delete", "d.fbox", &id(1)]), "Deleted 1 entries.\n");
    fixture.fails(&["recycle-bin", "delete", "d.fbox", &id(1)], 3, "recycle bin");
    fixture.fails(&["recycle-bin", "restore", "d.fbox", "other"], 3, "recycle bin");
    assert_eq!(fixture.ok(&["recycle-bin", "empty", "d.fbox"]), "Deleted 1 entries.\n");
}

#[test]
fn disks_are_maintained() {
    let fixture = Fixture::new();
    fixture.put("/a", "FIND ME");
    assert!(fixture.ok(&["defrag", "d.fbox"]).starts_with("Defragmented."));
    assert_eq!(fixture.ok(&["verify", "d.fbox"]), "Checked 1 files. Damaged: 0.\n");
    fixture.ok(&["backup", "d.fbox", "d.fbak"]);
    fixture.fails(&["backup", "d.fbox", "d.fbak"], 4, "already exists");
    fixture.fails(&["restore", "d.fbox", "e.fbox"], 7, "is not a virtual disk backup");

    let disk = fixture.path().join("d.fbox");
    let mut content = fs::read(&disk).unwrap();
    let position = content.windows(7).position(|window| window == b"FIND ME").unwrap();
    content[position] = b'f';
    fs::write(&disk, content).unwrap();
    let output = fixture.run(&["verify", "d.fbox"]);
    assert_eq!((output.code, output.text.as_str()), (7, "Checked 1 files. Damaged: 1.\n"));
    assert_eq!(output.error, "fbox: /a is damaged.\n");

    assert_eq!(fixture.ok(&["restore", "d.fbak", "d.fbox", "--overwrite"]), "Restored 'd.fbox'.\n");
    assert_eq!(fixture.ok(&["cat", "d.fbox", "/a"]), "FIND ME");
    fixture.fails(&["format", "d.fbox"], 2, "--force");
    fixture.ok(&["format", "d.fbox", "--force"]);
    assert_eq!(fixture.ok(&["ls", "d.fbox"]), "");
}

#[test]
fn the_arguments_are_consistent() {
    let fixture = Fixture::new();
    fixture.fails(&["frobnicate"], 2, "frobnicate");
    fixture.fails(&["create", "e.fbox", "-e", "rot13"], 2, "Aes256Gcm");
    fixture.fails(&["associate", "missing"], 3, "does not exist");
    assert!(fixture.ok(&["--version"]).starts_with("fbox "));
}
