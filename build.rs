// Resource compiler is optional: even a minimal Windows Rust installation
// can build the application without the Explorer icon.
use std::{env, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=assets/lumiv.ico");
    println!("cargo:rerun-if-changed=assets/lumiv-mark.ico");
    println!("cargo:rerun-if-changed=assets/lumiv-taskbar.ico");
    println!("cargo:rerun-if-changed=assets/document-photo.ico");
    println!("cargo:rerun-if-changed=assets/document-video.ico");
    println!("cargo:rerun-if-changed=assets/win.rc");
    let target = env::var("TARGET").unwrap();
    if !target.contains("windows") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let msvc = target.ends_with("msvc");
    let obj = out.join(if msvc { "app.res" } else { "app.o" });
    let mut cmd = if msvc {
        Command::new("rc.exe")
    } else if cfg!(windows) {
        Command::new("windres")
    } else {
        Command::new("x86_64-w64-mingw32-windres")
    };
    if msvc {
        cmd.args(["/nologo", "/fo"]).arg(&obj).arg("assets/win.rc");
    } else {
        if !cfg!(windows) {
            cmd.arg("--preprocessor=cpp");
        }
        cmd.args(["-O", "coff", "-i", "assets/win.rc", "-o"])
            .arg(&obj);
    }
    match cmd.status() {
        Ok(s) if s.success() => println!("cargo:rustc-link-arg-bin=lumiv={}", obj.display()),
        Ok(_) => panic!("Failed to compile icon resource."),
        Err(_) => println!(
            "cargo:warning=Resource compiler not found, using the default application icon."
        ),
    }
}
