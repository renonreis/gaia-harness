use duracao::{Erro, ler};

#[test]
fn soma_as_unidades() {
    assert_eq!(ler("1h30m"), Ok(5400));
    assert_eq!(ler("45s"), Ok(45));
}

#[test]
fn recusa_texto_invalido() {
    assert_eq!(ler(""), Err(Erro::Vazia));
    assert_eq!(ler("h"), Err(Erro::SemNumero('h')));
    assert_eq!(ler("2d"), Err(Erro::Unidade('d')));
}
