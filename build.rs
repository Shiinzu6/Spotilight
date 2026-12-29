use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=Spotilight.ico");
    println!("cargo:rerun-if-changed=Spotilight.rc");
    println!("cargo:rerun-if-env-changed=RC");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // rc.exe n'existe que sous Windows. Depuis un autre système, seul
    // `cargo check --target x86_64-pc-windows-msvc` est possible, sans ressources.
    if !cfg!(windows) && env::var_os("RC").is_none() {
        println!("cargo:warning=Ressources Windows ignorées : compilation croisée sans rc.exe");
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let dest = out.join("Spotilight.res");
    // Le numéro de version n'est écrit que dans Cargo.toml.
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let script = out.join("Spotilight.rc");
    let source = std::fs::read_to_string("Spotilight.rc")
        .unwrap()
        .replace(
            "VERSION_NOMBRES",
            &format!("{},0", version.replace('.', ",")),
        )
        .replace("VERSION_TEXTE", &version);
    std::fs::write(&script, source).unwrap();
    let compiler = env::var_os("RC")
        .map(PathBuf::from)
        .or_else(|| {
            let bin = PathBuf::from(env::var_os("ProgramFiles(x86)")?).join("Windows Kits/10/bin");
            bin.read_dir()
                .ok()?
                .flatten()
                .map(|d| d.path().join("x64/rc.exe"))
                .filter(|p| p.is_file())
                .max()
        })
        .unwrap_or_else(|| PathBuf::from("rc.exe"));
    let status = Command::new(compiler)
        .arg("/nologo")
        .arg("/fo")
        .arg(&dest)
        // L'icône est cherchée à côté de Cargo.toml.
        .arg("/i")
        .arg(env::var_os("CARGO_MANIFEST_DIR").unwrap())
        // Chemin relatif : llvm-rc prendrait « /Users » pour une option.
        .arg("Spotilight.rc")
        .current_dir(&out)
        .status()
        .expect("Windows SDK rc.exe requis");
    assert!(
        status.success(),
        "Échec de la compilation des ressources de Spotilight"
    );
    println!("cargo:rustc-link-arg={}", dest.display());
}
