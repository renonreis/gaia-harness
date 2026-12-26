use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::{fs, process};

pub fn projeto() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// Pasta temporária própria do teste, apagada no fim.
pub struct Pasta(pub PathBuf);

impl Pasta {
    pub fn nova(nome: &str) -> Self {
        // Não usa /tmp: ele pode proibir a execução de arquivos, como no sandbox.
        let p = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{nome}-{}", process::id()));
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}

impl Drop for Pasta {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn rodar(comando: &mut Command, entrada: &str) -> Output {
    let mut filho = comando
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // O comando pode terminar sem ler a entrada; isso não é erro do teste.
    let _ = filho.stdin.take().unwrap().write_all(entrada.as_bytes());
    filho.wait_with_output().unwrap()
}
