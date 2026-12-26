//! Riscos na tela: os que ficam até limpar e os que somem sozinhos.

use crate::desenho::{com_alfa, opaca, raio, ret, Cor, Imagem, Ret, Tela};
use crate::controle::RASTRO;
use std::time::{Duration, Instant};

pub type Ponto = (f32, f32);

/// Um pedaço reto de um risco, em pontos da tela.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pedaco {
    pub a: Ponto,
    pub b: Ponto,
    pub grossura: f32,
    pub cor: Cor,
}

impl Pedaco {
    pub fn lugar(&self) -> Ret {
        let ((ax, ay), (bx, by)) = (self.a, self.b);
        ret(ax.min(bx), ay.min(by), (ax - bx).abs(), (ay - by).abs()).menor(-self.grossura / 2.0 - 2.0)
    }
}

/// O retângulo em volta de todos. None se não houver nenhum.
pub fn em_volta(lugares: impl Iterator<Item = Ret>) -> Option<Ret> {
    lugares.reduce(|a, b| a.uniao(&b))
}

/// Uma folha transparente do tamanho da tela, com os riscos que ficam.
#[derive(Default)]
pub struct Folha {
    pedacos: Vec<Pedaco>,
    /// Muda quando a folha é limpa.
    pub versao: u32,
    /// Os primeiros `prontos` pedaços já desenhados, para não refazer tudo a cada movimento.
    imagem: Imagem,
    prontos: usize,
}

impl Folha {
    pub fn vazia(&self) -> bool {
        self.pedacos.is_empty()
    }

    pub fn quantos(&self) -> usize {
        self.pedacos.len()
    }

    pub fn riscar(&mut self, p: Pedaco) {
        self.pedacos.push(p);
    }

    pub fn limpar(&mut self) {
        *self = Folha { versao: self.versao + 1, ..Folha::default() };
    }

    /// Onde estão os pedaços a partir do número `n`.
    pub fn desde(&self, n: usize) -> Option<Ret> {
        em_volta(self.pedacos.get(n..)?.iter().map(Pedaco::lugar))
    }

    pub fn imagem(&mut self, w: usize, h: usize, escala: f32) -> &Imagem {
        if (self.imagem.w, self.imagem.h) != (w, h) {
            self.imagem = Imagem { w, h, pontos: vec![0; w * h] };
            self.prontos = 0;
        }
        let mut t = Tela::nova(&mut self.imagem.pontos, w, h, escala);
        for p in &self.pedacos[self.prontos..] {
            t.risco(p);
        }
        self.prontos = self.pedacos.len();
        &self.imagem
    }
}

/// Um pedaço que some com o tempo. O traço exato depende da idade.
#[derive(Clone, Copy, Debug)]
pub struct Viva {
    pub a: Ponto,
    pub b: Ponto,
    pub em: Instant,
    pub efeito: u8,
}

/// O que foi riscado num monitor.
#[derive(Default)]
pub struct Riscos {
    pub marca: Folha,
    pub quadro: Folha,
    /// Trechos escondidos, cada um com a tela em mosaico de quando foi feito.
    pub borroes: Vec<(Ret, Option<Imagem>)>,
    pub vivas: Vec<Viva>,
}

impl Riscos {
    /// Há algo que fica na tela até alguém limpar.
    pub fn ficam(&self) -> bool {
        !self.marca.vazia() || !self.borroes.is_empty()
    }

    /// Com o quadro aberto, limpa só o quadro.
    pub fn limpar(&mut self, so_o_quadro: bool) {
        self.quadro.limpar();
        if !so_o_quadro {
            self.marca.limpar();
            self.borroes.clear();
            self.vivas.clear();
        }
    }

    /// Tira os que já sumiram. Verdadeiro se havia algum: a tela precisa ser refeita.
    pub fn envelhecer(&mut self, agora: Instant) -> bool {
        let havia = !self.vivas.is_empty();
        self.vivas.retain(|v| agora.saturating_duration_since(v.em) < vida(v.efeito));
        havia
    }
}

/// Quanto tempo um risco fica na tela.
pub fn vida(efeito: u8) -> Duration {
    Duration::from_millis(if efeito == RASTRO { 700 } else { 4000 })
}

/// Como está um risco depois de `idade` segundos.
pub fn viva(efeito: u8, a: Ponto, b: Ponto, idade: f32, tamanho: f32, cor: u32) -> Pedaco {
    if efeito == RASTRO {
        let k = (1.0 - idade / 0.7).clamp(0.0, 1.0);
        return Pedaco { a, b, grossura: tamanho * (0.3 + 0.7 * k), cor: com_alfa(cor, 0.8 * k) };
    }
    Pedaco { a, b, grossura: tamanho, cor: com_alfa(cor, ((4.0 - idade) / 1.5).clamp(0.0, 1.0)) }
}

/// Grossura dos riscos que somem.
pub fn grossura(efeito: u8, tamanho: u8) -> f32 {
    if efeito == RASTRO { 5.0 + raio(tamanho) / 9.0 } else { caneta(tamanho) }
}

fn caneta(tamanho: u8) -> f32 {
    3.0 + tamanho as f32 * 0.08
}

/// Grossura e cor da caneta: no quadro branco ou no marca-texto.
pub fn ponta(quadro: bool, tamanho: u8, cor: u32) -> (f32, Cor) {
    match quadro {
        // Tinta branca não aparece no quadro.
        true => (caneta(tamanho), opaca(if cor == 0xFF_FFFF { 0x26262B } else { cor })),
        false => (12.0 + tamanho as f32 * 0.35, com_alfa(cor, 0.42)),
    }
}
