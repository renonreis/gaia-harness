//! O sandbox precisa compilar com a mesma versão do Rust que o projeto fixa.

fn entre<'a>(texto: &'a str, antes: &str, depois: &str) -> &'a str {
    let (_, resto) = texto.split_once(antes).unwrap();
    resto.split_once(depois).unwrap().0
}

#[test]
fn sandbox_usa_o_rust_do_projeto() {
    let projeto = include_str!("../rust-toolchain.toml");
    let imagem = include_str!("../sandbox/Dockerfile.tarefa");
    assert_eq!(
        entre(imagem, "FROM rust:", "-slim"),
        entre(projeto, "channel = \"", "\"")
    );
}
