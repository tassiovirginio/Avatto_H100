//! O que os efeitos põem em cada monitor, de cima para baixo.

use crate::config::Config;
use crate::controle::{Apoio, ANEL, CORTINA, DESFOQUE, LUPA};
use crate::desenho::{alcance, com_alfa, efeito, onda, opaca, raio, ret, Fontes, Imagem, Lado, Ret, Tela};
use crate::tinta::{em_volta, grossura, ponta, viva, Pedaco, Ponto, Riscos};
use std::time::{Duration, Instant};

pub const ONDA: Duration = Duration::from_millis(700);
const VAZIO: Ret = ret(0.0, 0.0, 0.0, 0.0);

/// Os efeitos que precisam de uma foto da tela.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Foto {
    Lupa,
    Desfoque,
    Mosaico,
}

impl Foto {
    /// A foto do jeito que o efeito usa.
    pub fn preparar(self, i: Imagem) -> Imagem {
        const LINHAS: usize = 32;
        match self {
            Foto::Lupa => i,
            Foto::Desfoque => i.desfocada(),
            Foto::Mosaico => i.reduzir(LINHAS * i.w / i.h.max(1), LINHAS),
        }
    }
}

/// O que mostrar em todos os monitores.
#[derive(Clone, Debug, PartialEq)]
pub struct Cena {
    /// O efeito do ponteiro, se estiver aberto.
    pub efeito: Option<u8>,
    pub apoio: Option<Apoio>,
    pub preta: bool,
    pub fixo: bool,
    /// Há riscos ou borrões que continuam na tela sem nada aberto.
    pub fica: bool,
    /// Uma foto está a caminho: só aparece o que deve sair nela.
    pub na_foto: bool,
    pub config: Config,
}

impl Cena {
    pub fn foto(&self) -> Option<Foto> {
        match (self.apoio, self.efeito) {
            (Some(Apoio::Borrao), _) => Some(Foto::Mosaico),
            (_, Some(LUPA)) => Some(Foto::Lupa),
            (_, Some(DESFOQUE)) => Some(Foto::Desfoque),
            _ => None,
        }
    }

    /// Os cliques são nossos. Sem nada aberto, eles passam para o que está embaixo.
    pub fn segura_o_mouse(&self) -> bool {
        self.preta || self.apoio.is_some() || self.efeito.is_some()
    }
}

/// Tudo de que depende a imagem de um monitor. Comparar dois diz o que redesenhar.
#[derive(Clone, Debug, PartialEq)]
pub struct Desenhado {
    pub cena: Cena,
    pub ponto: Option<Ponto>,
    /// O trecho que está sendo escolhido para o borrão.
    pub trecho: Option<Ret>,
    /// Quanto falta da pausa, em segundos.
    pub falta: u64,
    pub dica: Option<String>,
    limpezas: (u32, u32),
    borroes: usize,
    riscos: (usize, usize),
    vivas: Option<Ret>,
}

impl Desenhado {
    pub fn novo(cena: Cena, ponto: Option<Ponto>, trecho: Option<Ret>, falta: u64, dica: Option<String>, r: &Riscos) -> Self {
        let tamanho = cena.config.tamanho;
        let vivas = em_volta(r.vivas.iter().map(|v| {
            Pedaco { a: v.a, b: v.b, grossura: grossura(v.efeito, tamanho), cor: 0 }.lugar()
        }));
        Desenhado {
            cena, ponto, trecho, falta, dica, vivas,
            limpezas: (r.marca.versao, r.quadro.versao),
            borroes: r.borroes.len(),
            riscos: (r.marca.quantos(), r.quadro.quantos()),
        }
    }

    /// O pedaço que acompanha o ponteiro.
    fn lugar(&self) -> Option<Ret> {
        let (x, y) = self.ponto?;
        let c = &self.cena.config;
        match (self.cena.apoio, self.cena.efeito) {
            (Some(a @ (Apoio::Marcar | Apoio::Quadro)), _) => {
                let g = ponta(a == Apoio::Quadro, c.tamanho, c.cor).0 / 2.0 + 3.0;
                Some(ret(x - g, y - g, 2.0 * g, 2.0 * g))
            }
            (None, Some(e)) => Some(alcance(e, x, y, raio(c.tamanho))),
            _ => None,
        }
    }

    /// O que muda na tela ao passar de `antes` para este. None: tudo.
    pub fn diferenca(&self, antes: &Option<Desenhado>, r: &Riscos) -> Option<Ret> {
        let a = antes.as_ref().filter(|a| {
            a.cena == self.cena
                && a.falta == self.falta
                && a.dica == self.dica
                && a.limpezas == self.limpezas
                && a.borroes == self.borroes
                // A cortina cobre a tela a partir do ponteiro: sem ele, não há cortina.
                && (self.cena.efeito != Some(CORTINA) || a.ponto.is_some() == self.ponto.is_some())
        })?;
        let mudou = [
            a.lugar(), self.lugar(), a.vivas, self.vivas, a.trecho, self.trecho,
            r.marca.desde(a.riscos.0), r.quadro.desde(a.riscos.1),
        ];
        Some(em_volta(mudou.into_iter().flatten()).unwrap_or(VAZIO))
    }
}

/// Desenha um monitor, dentro do corte de `t`.
pub fn pintar(
    t: &mut Tela, f: &mut Fontes, d: &Desenhado, r: &mut Riscos, foto: Option<&Imagem>,
    onda_em: Option<Instant>, agora: Instant,
) {
    let (cena, c) = (&d.cena, &d.cena.config);
    let (w, h, e) = (t.w, t.h, t.escala);
    let (lw, lh) = (w as f32 / e, h as f32 / e);
    t.limpar(0);
    if cena.preta {
        return t.fundo(opaca(0));
    }
    if !cena.na_foto {
        if let Some(dica) = &d.dica {
            let l = f.normal.largura(dica, 16.0) + 44.0;
            let r = ret((lw - l) / 2.0, lh - 84.0, l, 44.0);
            t.caixa(r, 22.0, opaca(0x26262B));
            t.texto(&mut f.normal, dica, lw / 2.0, r.y + 28.0, 16.0, opaca(0xFFFFFF), Lado::Meio);
        }
        match cena.apoio {
            Some(Apoio::Branca) => return t.fundo(opaca(0xFFFFFF)),
            Some(Apoio::Contagem) => {
                pausa(t, f, d.falta, c, (lw, lh));
                return t.fundo(opaca(0x16181D));
            }
            Some(a @ (Apoio::Quadro | Apoio::Marcar)) => {
                if let Some((x, y)) = d.ponto {
                    let (g, cor) = ponta(a == Apoio::Quadro, c.tamanho, c.cor);
                    let g = g / 2.0;
                    let p = ret(x - g, y - g, 2.0 * g, 2.0 * g);
                    t.borda(p.menor(-1.0), g + 1.0, 1.5, com_alfa(0, 0.45));
                    t.borda(p, g, 1.5, opaca(cor));
                }
                if a == Apoio::Quadro {
                    t.imagem_por_baixo(r.quadro.imagem(w, h, e));
                    return t.grade();
                }
            }
            Some(Apoio::Borrao) => {
                if let Some(r) = d.trecho {
                    t.borda(r.menor(1.0), 0.0, 2.0, opaca(0xFFFFFF));
                    t.mosaico(r, foto);
                }
            }
            None => {
                for v in &r.vivas {
                    let idade = agora.saturating_duration_since(v.em).as_secs_f32();
                    t.risco(&viva(v.efeito, v.a, v.b, idade, grossura(v.efeito, c.tamanho), c.cor));
                }
                if let Some(qual) = cena.efeito {
                    efeito(t, c, qual, d.ponto, raio(c.tamanho), foto, 1.0);
                    if let (ANEL, Some(o), Some(p)) = (qual, onda_em, d.ponto) {
                        let k = agora.saturating_duration_since(o).as_secs_f32() / ONDA.as_secs_f32();
                        if k < 1.0 {
                            onda(t, c.cor, p, raio(c.tamanho), k);
                        }
                    }
                }
            }
        }
    }
    if !r.marca.vazia() {
        t.imagem_por_baixo(r.marca.imagem(w, h, e));
    }
    for (r, m) in &r.borroes {
        t.mosaico(*r, m.as_ref());
    }
}

/// O relógio grande da pausa.
fn pausa(t: &mut Tela, f: &mut Fontes, falta: u64, c: &Config, (w, h): (f32, f32)) {
    let total = c.pausa as f32 * 60.0;
    let branco = opaca(0xFFFFFF);
    let px = (h * 0.36).min(w * 0.26);
    let (titulo, relogio) = match falta {
        0 => ("Vamos voltar?", "0:00".to_string()),
        n => ("Pausa", format!("{}:{:02}", n / 60, n % 60)),
    };
    t.texto(&mut f.normal, titulo, w / 2.0, h * 0.27, h * 0.06, opaca(0xB9BDC7), Lado::Meio);
    t.texto(&mut f.forte, &relogio, w / 2.0, h * 0.5 + px * 0.36, px, branco, Lado::Meio);
    let barra = ret(w * 0.25, h * 0.76, w * 0.5, 10.0);
    t.caixa(barra, 5.0, opaca(0x33363F));
    t.caixa(ret(barra.x, barra.y, barra.w * (falta as f32 / total).min(1.0), 10.0), 5.0, opaca(c.cor));
}
