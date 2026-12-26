// Não é mostrado ao agente. Confere o comportamento sem depender do teste que ele escreveu.
use duracao::{Erro, ler};

#[test]
fn numero_sem_unidade_e_erro() {
    for texto in ["1h30", "30", "1h30m5"] {
        assert!(ler(texto).is_err(), "{texto} foi aceito");
    }
}

#[test]
fn o_que_funcionava_continua() {
    assert_eq!(ler("1h30m"), Ok(5400));
    assert_eq!(ler("1h30m5s"), Ok(5405));
    assert_eq!(ler("0s"), Ok(0));
    assert_eq!(ler(""), Err(Erro::Vazia));
    assert_eq!(ler("h"), Err(Erro::SemNumero('h')));
}
