use std::env;
use std::process::ExitCode;

const USO: &str = "Uso: gaia --version | --help";

/// `0.1.0 (a1b2c3d)`. O commit vem de `scripts/versao.sh`; fora dele, aparece `dev`.
fn versao() -> String {
    let commit = option_env!("GAIA_COMMIT").unwrap_or("dev");
    format!("{} ({commit})", env!("CARGO_PKG_VERSION"))
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--version" | "-V"] => println!("gaia {}", versao()),
        ["--help" | "-h"] => println!("{USO}"),
        _ => {
            eprintln!("{USO}");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}
