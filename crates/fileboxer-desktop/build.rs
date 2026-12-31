//! Gives the application its icon and the version of the compiler.

use std::{env, process::Command};

fn main() {
    let compiler = env::var("RUSTC").ok().and_then(|path| Command::new(path).arg("--version").output().ok());
    let version = compiler.map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned()).unwrap_or_default();
    // Only the name and the number: the rest changes between compilers of the same version.
    let version: Vec<&str> = version.split(' ').take(2).collect();
    println!("cargo::rustc-env=FILEBOXER_COMPILER={}", version.join(" "));
    println!("cargo::rerun-if-changed=build.rs");

    #[cfg(windows)]
    {
        println!("cargo::rerun-if-changed=assets/fileboxer.ico");
        winresource::WindowsResource::new()
            .set_icon("assets/fileboxer.ico")
            .set("ProductName", "FileBoxer")
            .set("FileDescription", "FileBoxer")
            .compile()
            .expect("the resources are valid");
    }
}
