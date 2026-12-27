#[cfg(target_os = "macos")]
fn main() {
    use cef::{args::Args, library_loader::LibraryLoader, sandbox::Sandbox};
    let args = Args::new();
    // Le même exécutable sert d'auxiliaire : Chromium le lance alors avec `--type=…`.
    let helper = std::env::args().any(|arg| arg.starts_with("--type="));
    let _sandbox = helper.then(|| {
        let mut sandbox = Sandbox::new();
        sandbox.initialize(args.as_main_args());
        sandbox
    });
    let exe = std::env::current_exe().expect("chemin de l’exécutable");
    let library = LibraryLoader::new(&exe, helper);
    assert!(library.load(), "moteur Chromium introuvable dans l’application");
    let code = ferrox::run(&args, std::ptr::null_mut());
    drop(library);
    std::process::exit(code);
}

#[cfg(target_os = "linux")]
fn main() {
    std::process::exit(ferrox::run(&cef::args::Args::new(), std::ptr::null_mut()));
}

#[cfg(target_os = "windows")]
fn main() {
    eprintln!("Sous Windows, lancez ferrox.exe produit par packaging/windows.sh.");
}
