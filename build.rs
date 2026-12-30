use std::{env, fs::OpenOptions, io::Write, path::PathBuf, process::Command};

fn run(cmd: &mut Command) {
    assert!(
        cmd.status().expect("resource tool missing").success(),
        "{cmd:?}"
    );
}

fn main() {
    for file in ["app.manifest", "switch.rc", "assets"] {
        println!("cargo:rerun-if-changed={file}");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let obj = out.join("switch.o");
    if let Some(rc) = env::var_os("RC") {
        let res = out.join("switch.res");
        run(Command::new(rc)
            .args(["/d", "RAW_ICONS", "/fo"])
            .arg(&res)
            .arg("switch.rc"));
        OpenOptions::new()
            .append(true)
            .open(&res)
            .unwrap()
            .write_all(include_bytes!("assets/icon-resources.bin"))
            .unwrap();
        let cvtres = env::var_os("CVTRES").unwrap_or_else(|| "cvtres.exe".into());
        run(Command::new(cvtres)
            .args(["/nologo", "/machine:x64"])
            .arg(format!("/out:{}", obj.display()))
            .arg(res));
    } else {
        run(Command::new("windres")
            .args(["-i", "switch.rc", "-O", "coff", "-o"])
            .arg(&obj));
    }
    println!("cargo:rustc-link-arg={}", obj.display());
}
