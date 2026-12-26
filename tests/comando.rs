use std::process::Command;

fn gaia(args: &[&str]) -> std::process::Output {
    // Sem HOME e sem nenhuma variável: funciona sem a configuração pessoal.
    Command::new(env!("CARGO_BIN_EXE_gaia"))
        .args(args)
        .env_clear()
        .output()
        .unwrap()
}

#[test]
fn mostra_a_versao_sem_configuracao_pessoal() {
    let s = gaia(&["--version"]);
    assert!(s.status.success());
    let texto = String::from_utf8(s.stdout).unwrap();
    let esperado = format!("gaia {} (", env!("CARGO_PKG_VERSION"));
    assert!(texto.starts_with(&esperado), "{texto}");
}

#[test]
fn argumento_desconhecido_e_erro() {
    for args in [&["voar"][..], &[], &["--version", "x"]] {
        let s = gaia(args);
        assert_eq!(s.status.code(), Some(3), "{args:?}");
        assert!(s.stdout.is_empty());
    }
}
