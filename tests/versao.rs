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

/// Usa um `cargo` falso: o de verdade rodaria estes mesmos testes, sem fim.
#[test]
fn instalar_so_troca_a_versao_se_os_testes_passarem() {
    let c = Casa(Pasta::nova("instalar"));
    assert!(c.guardar("echo 'gaia 0.1.0 (aaa1)'"));

    let repo = c.0.0.join("repo");
    fs::create_dir_all(repo.join("scripts")).unwrap();
    for arquivo in ["scripts/versao.sh", "rust-toolchain.toml", ".gitignore"] {
        fs::copy(projeto().join(arquivo), repo.join(arquivo)).unwrap();
    }
    let falso = c.0.0.join("falso");
    fs::create_dir_all(&falso).unwrap();
    fs::write(
        falso.join("cargo"),
        r#"#!/bin/sh
echo "$1" >> "$CHAMADAS"
case $1 in
  --version) echo "cargo $(sed -n 's/^channel = "\(.*\)"/\1/p' rust-toolchain.toml) (falso)" ;;
  test) exit "$TESTES" ;;
  build)
    mkdir -p target/release
    printf '#!/bin/sh\necho "gaia 0.2.0 (%s)"\n' "$GAIA_COMMIT" > target/release/gaia
    chmod 755 target/release/gaia ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(falso.join("cargo"), fs::Permissions::from_mode(0o755)).unwrap();
    let git = |args: &[&str]| {
        let mut g = Command::new("git");
        g.args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args)
            .current_dir(&repo);
        assert!(rodar(&mut g, "").status.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    git(&["add", "-A"]);
    git(&["commit", "-qm", "test: base"]);

    let chamadas = c.0.0.join("chamadas");
    let instalar = |testes: &str| {
        fs::write(&chamadas, "").unwrap();
        let caminho = format!("{}:{}", falso.display(), std::env::var("PATH").unwrap());
        let s = rodar(
            Command::new(repo.join("scripts/versao.sh"))
                .arg("instalar")
                .env("PATH", caminho)
                .env("TESTES", testes)
                .env("CHAMADAS", &chamadas)
                .env("GAIA_RAIZ", c.0.0.join("raiz"))
                .env("GAIA_BIN", c.0.0.join("bin"))
                .env_remove("CARGO_TARGET_DIR"),
            "",
        );
        let erro = String::from_utf8(s.stderr).unwrap();
        (
            s.status.success(),
            erro,
            fs::read_to_string(&chamadas).unwrap(),
        )
    };

    let (ok, erro, feito) = instalar("1");
    assert!(!ok && erro.contains("os testes falharam"), "{erro}");
    assert_eq!(feito, "--version\ntest\n", "não devia compilar");
    assert_eq!(c.gaia("--version").1, "gaia 0.1.0 (aaa1)\n");

    let (ok, erro, feito) = instalar("0");
    assert!(ok, "{erro}");
    assert_eq!(feito, "--version\ntest\nbuild\n");
    assert!(c.gaia("--version").1.starts_with("gaia 0.2.0 ("));
}
