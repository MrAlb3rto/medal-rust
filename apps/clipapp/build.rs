use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

fn find_rc_exe() -> Option<PathBuf> {
    if let Some(dir) = env::var_os("WindowsSdkVerBinPath") {
        let candidate = PathBuf::from(dir).join("x64").join("rc.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(kits_bin)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path().join("x64").join("rc.exe"))
        .filter(|p| p.is_file())
        .collect();
    versions.sort();
    versions.pop()
}

fn main() {
    println!("cargo:rerun-if-changed=assets/clipapp.rc");
    println!("cargo:rerun-if-changed=assets/clipapp.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let Some(rc) = find_rc_exe() else {
        panic!("No se encontró rc.exe del Windows SDK para incrustar el icono de clipapp.exe");
    };
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let rc_file = manifest_dir.join("assets").join("clipapp.rc");
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let res_file = out_dir.join("clipapp.res");

    let status = Command::new(&rc)
        .args(["/nologo", "/fo"])
        .arg(&res_file)
        .arg(&rc_file)
        .status()
        .expect("Fallo al ejecutar rc.exe");
    if !status.success() {
        panic!("rc.exe falló con código {:?}", status.code());
    }
    println!("cargo:rustc-link-arg-bins={}", res_file.display());
}
