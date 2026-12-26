//! Uma versão ruim volta com um comando, sem depender do binário ruim.
mod comum;

use comum::{Pasta, projeto, rodar};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

struct Casa(Pasta);

impl Casa {
    fn versao(&self, args: &[&str]) -> (bool, String) {
        let mut c = Command::new(projeto().join("scripts/versao.sh"));
        c.args(args)
            .env("GAIA_RAIZ", self.0.0.join("raiz"))
            .env("GAIA_BIN", self.0.0.join("bin"));
        let s = rodar(&mut c, "");
        let texto = [s.stdout, s.stderr].concat();
        (
            s.status.success(),
            String::from_utf8_lossy(&texto).into_owned(),
        )
    }

    /// Cria um binário falso e tenta ativá-lo.
    fn guardar(&self, script: &str) -> bool {
        let b = self.0.0.join("candidato");
        fs::write(&b, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&b, fs::Permissions::from_mode(0o755)).unwrap();
        self.versao(&["guardar", b.to_str().unwrap()]).0
    }

    fn gaia(&self, arg: &str) -> (bool, String) {
        let s = rodar(Command::new(self.0.0.join("bin/gaia")).arg(arg), "");
        (s.status.success(), String::from_utf8(s.stdout).unwrap())
    }
}

#[test]
fn versao_ruim_volta_com_um_comando() {
    let c = Casa(Pasta::nova("volta"));
    assert!(!c.versao(&["voltar"]).0, "não havia para onde voltar");
    assert!(c.guardar("echo 'gaia 0.1.0 (aaa1)'"));
    assert!(!c.versao(&["voltar"]).0, "só havia uma versão");

    // Informa a versão, então é ativada, mas quebra no uso.
    assert!(c.guardar("[ \"$1\" = --version ] && echo 'gaia 0.2.0 (bbb2)' || exit 1"));
    assert!(!c.gaia("--help").0);
    let (ok, saida) = c.versao(&["voltar"]);
    assert!(
        ok && saida.contains("voltou de 0.2.0-bbb2 para 0.1.0-aaa1"),
        "{saida}"
    );
    assert_eq!(c.gaia("--help"), (true, "gaia 0.1.0 (aaa1)\n".into()));

    // A ruim continua guardada, para investigar.
    assert!(c.versao(&["listar"]).1.contains("  0.2.0-bbb2"));
}

#[test]
fn versao_que_nao_abre_nunca_e_ativada() {
    let c = Casa(Pasta::nova("abre"));
    assert!(c.guardar("echo 'gaia 0.1.0 (aaa1)'"));
    for ruim in ["exit 1", "echo outra coisa", "echo 'gaia ../../x (y)'"] {
        assert!(!c.guardar(ruim), "ativou: {ruim}");
    }
    assert_eq!(c.gaia("--version").1, "gaia 0.1.0 (aaa1)\n");
}
