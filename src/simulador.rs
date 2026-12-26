//! Um H100 de mentira, que fala os mesmos bytes do receptor sem fio nenhum.

use crate::protocolo as p;
use crate::usb::{self, Formato, Ponta, Porta};

/// Tipo comum; o valor real não é conhecido e o programa oficial o ignora.
pub const DADOS: u8 = 0x01;
const CHAVES: [u8; 5] = [0x3C, 0xA7, 0x01, 0xFE, 0x5B];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Botao {
    Segurar,
    Soltar,
    Fixar,
    CliqueDuplo,
    Aumentar,
    Diminuir,
    TelaPreta,
}

pub struct Simulador {
    lado: Ponta,
    botoes: u8,
    enviadas: usize,
    /// Última resposta válida do computador.
    pub visor: Option<p::Saida>,
    pub vibracoes: u32,
}

impl Simulador {
    pub fn novo() -> std::io::Result<(Self, Porta)> {
        let formato =
            Formato { entrada_numerada: false, id_saida: 0, bytes_saida: p::TAMANHO_SAIDA };
        let (lado, porta) = usb::par(formato)?;
        let s = Simulador { lado, botoes: 0, enviadas: 0, visor: None, vibracoes: 0 };
        Ok((s, porta))
    }

    fn enviar(&mut self, tipo: u8, botoes: u8) {
        let chave = CHAVES[self.enviadas % CHAVES.len()];
        self.enviadas += 1;
        self.lado.enviar(&p::montar_entrada(p::Entrada { tipo, botoes, valor: 0 }, chave));
    }

    /// Chamada periódica, como a do aparelho. Lê as respostas pendentes.
    pub fn pulso(&mut self) {
        self.ler_respostas();
        self.enviar(p::CHAMADA, 0);
    }

    pub fn ler_respostas(&mut self) {
        let mut b = [0; 64];
        while let Some(n) = self.lado.receber(&mut b) {
            let Some(lida) = b[..n].get(1..).and_then(p::ler_saida) else { continue };
            self.visor = Some(lida);
            if lida.vibrar {
                self.vibracoes += 1;
                self.momento(p::VIBROU);
            }
        }
    }

    fn momento(&mut self, botao: u8) {
        self.enviar(DADOS, self.botoes | botao);
        self.enviar(DADOS, self.botoes);
    }

    pub fn apertar(&mut self, b: Botao) {
        match b {
            Botao::Segurar => self.botoes |= p::SEGURANDO,
            Botao::Soltar => self.botoes &= !(p::SEGURANDO | p::FIXAR),
            Botao::Fixar => self.botoes = self.botoes & !p::SEGURANDO | p::FIXAR,
            Botao::CliqueDuplo => return self.momento(p::PROXIMO_EFEITO),
            Botao::Aumentar => return self.momento(p::AUMENTAR),
            Botao::Diminuir => return self.momento(p::DIMINUIR),
            Botao::TelaPreta => return self.enviar(p::TELA_PRETA, 0),
        }
        self.enviar(DADOS, self.botoes);
    }
}
