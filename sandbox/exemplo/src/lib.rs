//! Lê durações curtas, como `1h30m`, e devolve o total em segundos.

use thiserror::Error;

#[derive(Debug, PartialEq, Eq, Error)]
pub enum Erro {
    #[error("duração vazia")]
    Vazia,
    #[error("unidade desconhecida: {0}")]
    Unidade(char),
    #[error("falta o número antes de {0}")]
    SemNumero(char),
    #[error("número grande demais")]
    Grande,
}

pub fn ler(texto: &str) -> Result<u64, Erro> {
    if texto.is_empty() {
        return Err(Erro::Vazia);
    }
    let mut total: u64 = 0;
    let mut numero: Option<u64> = None;
    for c in texto.chars() {
        if let Some(digito) = c.to_digit(10) {
            let maior = numero
                .unwrap_or(0)
                .checked_mul(10)
                .and_then(|n| n.checked_add(u64::from(digito)))
                .ok_or(Erro::Grande)?;
            numero = Some(maior);
            continue;
        }
        let fator = match c {
            'h' => 3600,
            'm' => 60,
            's' => 1,
            _ => return Err(Erro::Unidade(c)),
        };
        let n = numero.take().ok_or(Erro::SemNumero(c))?;
        total = n
            .checked_mul(fator)
            .and_then(|parte| total.checked_add(parte))
            .ok_or(Erro::Grande)?;
    }
    Ok(total)
}
