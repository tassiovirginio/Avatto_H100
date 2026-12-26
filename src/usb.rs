//! Acha o receptor H100 e conversa com ele. Cada sistema tem o seu jeito.

use crate::protocolo as p;

#[cfg_attr(unix, path = "usb/linux.rs")]
#[cfg_attr(windows, path = "usb/windows.rs")]
mod so;
pub use so::*;

/// O que o descritor diz sobre a interface do fabricante.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Formato {
    pub entrada_numerada: bool,
    pub id_saida: u8,
    pub bytes_saida: usize,
}

/// Lê o descritor HID. Devolve Formato se for a interface do fabricante.
pub fn ler_descritor(desc: &[u8]) -> Option<Formato> {
    #[derive(Clone, Copy, Default)]
    struct Global {
        pagina: u32,
        relatorio: u8,
        bits: u32,
        quantidade: u32,
    }
    let mut g = Global::default();
    let mut pilha = vec![];
    let (mut nosso, mut numerado, mut id_saida, mut saida) = (false, false, 0, 0u32);
    let mut i = 0;
    while i < desc.len() {
        let cab = desc[i];
        if cab == 0xFE {
            // Item longo: só pula.
            i += 3 + *desc.get(i + 1)? as usize;
            continue;
        }
        let n = [0, 1, 2, 4][(cab & 3) as usize];
        let fim = (i + 1 + n).min(desc.len());
        let v = desc[i + 1..fim].iter().rev().fold(0u32, |v, b| v << 8 | *b as u32);
        i += 1 + n;
        match cab & 0xFC {
            0x04 => g.pagina = v,
            0x74 => g.bits = v,
            0x94 => g.quantidade = v,
            0x84 => {
                g.relatorio = v as u8;
                numerado = true;
            }
            0xA4 => pilha.push(g),
            0xB4 => g = pilha.pop().unwrap_or(g),
            0xA0 if g.pagina == p::PAGINA_DE_USO => nosso = true,
            0x90 if g.pagina == p::PAGINA_DE_USO => {
                id_saida = g.relatorio;
                saida = saida.saturating_add(g.bits.saturating_mul(g.quantidade));
            }
            _ => {}
        }
    }
    // Um relatório de verdade é pequeno; o limite protege de um descritor estragado.
    let bytes_saida = (saida as usize / 8).clamp(p::TAMANHO_SAIDA, 1024);
    nosso.then_some(Formato { entrada_numerada: numerado, id_saida, bytes_saida })
}
