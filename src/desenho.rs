//! Desenha formas, letras e os efeitos numa imagem na memória.

use crate::config::Config;
use crate::controle::{ANEL, CAIXA, CORTINA, DESFOQUE, FAIXA, HOLOFOTE, LUPA, TINTA};
use crate::fonte::Fonte;
use crate::tinta::Pedaco;

/// Retângulo em pontos da imagem ou da tela, conforme o uso.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ret {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn ret(x: f32, y: f32, w: f32, h: f32) -> Ret {
    Ret { x, y, w, h }
}

impl Ret {
    pub fn contem(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }

    pub fn uniao(&self, o: &Ret) -> Ret {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        ret(x, y, (self.x + self.w).max(o.x + o.w) - x, (self.y + self.h).max(o.y + o.h) - y)
    }

    pub fn corte(&self, o: &Ret) -> Ret {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        ret(
            x,
            y,
            ((self.x + self.w).min(o.x + o.w) - x).max(0.0),
            ((self.y + self.h).min(o.y + o.h) - y).max(0.0),
        )
    }

    pub fn menor(&self, m: f32) -> Ret {
        ret(self.x + m, self.y + m, self.w - 2.0 * m, self.h - 2.0 * m)
    }
}

/// Cor com transparência: 0xAARRGGBB, sem multiplicar.
pub type Cor = u32;

pub const fn opaca(rgb: u32) -> Cor {
    0xFF00_0000 | rgb
}

pub fn com_alfa(rgb: u32, a: f32) -> Cor {
    ((a.clamp(0.0, 1.0) * 255.0 + 0.5) as u32) << 24 | rgb & 0xFF_FFFF
}

/// Põe `cor` sobre um ponto já multiplicado pela transparência.
fn misturar(p: &mut u32, cor: Cor, cobertura: f32) {
    let a = ((cor >> 24) as f32 * cobertura + 0.5) as u32;
    if a == 0 {
        return;
    }
    let canal = |d: u32| {
        let c = if d == 24 { 255 } else { cor >> d & 255 };
        ((c * a + (*p >> d & 255) * (255 - a) + 127) / 255) << d
    };
    *p = canal(24) | canal(16) | canal(8) | canal(0);
}

/// Põe `fundo`, já multiplicado, por baixo do que o ponto tem.
fn por_baixo(p: &mut u32, fundo: u32) {
    let falta = 255 - (*p >> 24);
    if falta == 0 || fundo == 0 {
        return;
    }
    let canal = |d: u32| (((fundo >> d & 255) * falta + 127) / 255 + (*p >> d & 255)).min(255) << d;
    *p = canal(24) | canal(16) | canal(8) | canal(0);
}

/// Distância até a borda de uma caixa de cantos redondos com centro em zero; negativa por dentro.
fn ate_a_caixa(x: f32, y: f32, lx: f32, ly: f32, raio: f32) -> f32 {
    let (dx, dy) = (x.abs() - lx + raio, y.abs() - ly + raio);
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - raio
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Imagem {
    pub w: usize,
    pub h: usize,
    pub pontos: Vec<u32>,
}

impl Imagem {
    /// Desfaz o giro da tela. A foto vem como o monitor a recebe: espelhada, se `giro` for 4
    /// ou mais, e depois girada 90 graus para a esquerda, `giro % 4` vezes.
    pub fn em_pe(self, giro: u32) -> Imagem {
        if giro == 0 {
            return self;
        }
        let deitada = giro % 2 == 1;
        let (w, h) = if deitada { (self.h, self.w) } else { (self.w, self.h) };
        let mut pontos = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let x = if giro >= 4 { w - 1 - x } else { x };
                let (fx, fy) = match giro % 4 {
                    0 => (x, y),
                    1 => (y, self.h - 1 - x),
                    2 => (self.w - 1 - x, self.h - 1 - y),
                    _ => (self.w - 1 - y, x),
                };
                pontos.push(self.pontos[fy * self.w + fx]);
            }
        }
        Imagem { w, h, pontos }
    }

    /// Encolhe para `w` por `h`; cada ponto é a média do pedaço que ele cobre.
    pub fn reduzir(&self, w: usize, h: usize) -> Imagem {
        let (w, h) = (w.clamp(1, self.w.max(1)), h.clamp(1, self.h.max(1)));
        let mut pontos = Vec::with_capacity(w * h);
        for y in 0..h {
            let (y0, y1) = (y * self.h / h, (y + 1) * self.h / h);
            for x in 0..w {
                let (x0, x1) = (x * self.w / w, (x + 1) * self.w / w);
                let mut soma = [0u32; 3];
                for l in y0..y1 {
                    for p in &self.pontos[l * self.w + x0..l * self.w + x1] {
                        soma[0] += p >> 16 & 255;
                        soma[1] += p >> 8 & 255;
                        soma[2] += p & 255;
                    }
                }
                let n = ((y1 - y0) * (x1 - x0)).max(1) as u32;
                pontos.push(opaca((soma[0] / n) << 16 | (soma[1] / n) << 8 | (soma[2] / n)));
            }
        }
        Imagem { w, h, pontos }
    }

    /// Uma cópia desfocada e um pouco mais escura. É menor que a original: quem desenha amplia.
    pub fn desfocada(&self) -> Imagem {
        // O desfoque acompanha a altura, para o texto de um slide ficar ilegível em qualquer tela.
        let fator = (self.h as f32 / 270.0).round().max(1.0) as usize;
        let mut i = self.reduzir(self.w / fator, self.h / fator);
        for _ in 0..3 {
            i = i.media(true).media(false);
        }
        for p in &mut i.pontos {
            let canal = |d: u32| ((*p >> d & 255) * 4 / 5) << d;
            *p = 0xFF00_0000 | canal(16) | canal(8) | canal(0);
        }
        i
    }

    /// Troca cada ponto pela média dos cinco em volta, deitados ou em pé.
    fn media(&self, deitada: bool) -> Imagem {
        const LADO: usize = 2;
        let mut pontos = Vec::with_capacity(self.pontos.len());
        for y in 0..self.h {
            for x in 0..self.w {
                let mut soma = [0u32; 3];
                for k in 0..=2 * LADO {
                    let (x, y) = match deitada {
                        true => ((x + k).saturating_sub(LADO).min(self.w - 1), y),
                        false => (x, (y + k).saturating_sub(LADO).min(self.h - 1)),
                    };
                    let p = self.pontos[y * self.w + x];
                    soma[0] += p >> 16 & 255;
                    soma[1] += p >> 8 & 255;
                    soma[2] += p & 255;
                }
                let [r, g, b] = soma.map(|s| s / (2 * LADO as u32 + 1));
                pontos.push(opaca(r << 16 | g << 8 | b));
            }
        }
        Imagem { w: self.w, h: self.h, pontos }
    }

    /// Cor no meio de quatro pontos vizinhos.
    fn em(&self, x: f32, y: f32) -> u32 {
        let (x, y) = ((x - 0.5).clamp(0.0, self.w as f32 - 1.0), (y - 0.5).clamp(0.0, self.h as f32 - 1.0));
        let (xi, yi) = (x as usize, y as usize);
        let (fx, fy) = (x - xi as f32, y - yi as f32);
        let p = |x: usize, y: usize| self.pontos[y.min(self.h - 1) * self.w + x.min(self.w - 1)];
        let (a, b, c, d) = (p(xi, yi), p(xi + 1, yi), p(xi, yi + 1), p(xi + 1, yi + 1));
        let canal = |s: u32| {
            let v = |p: u32| (p >> s & 255) as f32;
            let cima = v(a) + (v(b) - v(a)) * fx;
            let baixo = v(c) + (v(d) - v(c)) * fx;
            ((cima + (baixo - cima) * fy + 0.5) as u32) << s
        };
        0xFF00_0000 | canal(16) | canal(8) | canal(0)
    }
}

pub struct Fontes {
    pub normal: Fonte,
    pub forte: Fonte,
}

impl Fontes {
    pub fn novas() -> Self {
        Fontes {
            normal: Fonte::nova(include_bytes!("../dados/Regular.ttf")),
            forte: Fonte::nova(include_bytes!("../dados/Bold.ttf")),
        }
    }
}

#[derive(Clone, Copy)]
pub enum Lado {
    Esquerda,
    Meio,
    Direita,
}

/// Uma imagem em desenho. As medidas dos métodos são multiplicadas por `escala`.
pub struct Tela<'a> {
    pub pontos: &'a mut [u32],
    pub w: usize,
    pub h: usize,
    pub escala: f32,
    /// Só este pedaço muda, em pontos da imagem.
    pub corte: Ret,
}

impl<'a> Tela<'a> {
    pub fn nova(pontos: &'a mut [u32], w: usize, h: usize, escala: f32) -> Self {
        Tela { pontos, w, h, escala, corte: ret(0.0, 0.0, w as f32, h as f32) }
    }

    pub fn cortar(&mut self, r: Ret) {
        let e = self.escala;
        let toda = ret(0.0, 0.0, self.w as f32, self.h as f32);
        let r = ret(r.x * e, r.y * e, r.w * e, r.h * e);
        self.corte = toda.corte(&ret(r.x.floor(), r.y.floor(), r.w.ceil() + 1.0, r.h.ceil() + 1.0));
    }

    pub fn sem_corte(&mut self) {
        self.corte = ret(0.0, 0.0, self.w as f32, self.h as f32);
    }

    /// Chama `f` em cada ponto de `r` (pontos da imagem) dentro do corte.
    fn varrer(&mut self, r: Ret, mut f: impl FnMut(&mut u32, f32, f32)) {
        let r = r.corte(&self.corte);
        let (x0, x1) = (r.x.floor() as usize, ((r.x + r.w).ceil() as usize).min(self.w));
        let (y0, y1) = (r.y.floor() as usize, ((r.y + r.h).ceil() as usize).min(self.h));
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        for y in y0..y1 {
            for (i, p) in self.pontos[y * self.w + x0..y * self.w + x1].iter_mut().enumerate() {
                f(p, (x0 + i) as f32 + 0.5, y as f32 + 0.5);
            }
        }
    }

    /// Troca tudo dentro do corte, sem misturar.
    pub fn limpar(&mut self, cor: u32) {
        self.varrer(self.corte, |p, _, _| *p = cor);
    }

    pub fn caixa(&mut self, r: Ret, raio: f32, cor: Cor) {
        let e = self.escala;
        let (mx, my) = ((r.x + r.w / 2.0) * e, (r.y + r.h / 2.0) * e);
        let (lx, ly) = (r.w / 2.0 * e, r.h / 2.0 * e);
        let raio = (raio * e).min(lx).min(ly).max(0.0);
        self.varrer(ret(mx - lx - 1.0, my - ly - 1.0, 2.0 * lx + 2.0, 2.0 * ly + 2.0), |p, x, y| {
            let d = ate_a_caixa(x - mx, y - my, lx, ly, raio);
            misturar(p, cor, (0.5 - d).clamp(0.0, 1.0));
        });
    }

    pub fn borda(&mut self, r: Ret, raio: f32, grossura: f32, cor: Cor) {
        let e = self.escala;
        let (mx, my) = ((r.x + r.w / 2.0) * e, (r.y + r.h / 2.0) * e);
        let (lx, ly) = (r.w / 2.0 * e, r.h / 2.0 * e);
        let (raio, g) = ((raio * e).min(lx).min(ly), grossura * e / 2.0);
        self.varrer(ret(mx - lx - 1.0, my - ly - 1.0, 2.0 * lx + 2.0, 2.0 * ly + 2.0), |p, x, y| {
            let d = ate_a_caixa(x - mx, y - my, lx, ly, raio) + g;
            misturar(p, cor, (g + 0.5 - d.abs()).clamp(0.0, 1.0));
        });
    }

    /// Copia uma imagem opaca, do mesmo tamanho em pontos, para o lugar de `r`.
    pub fn colar(&mut self, i: &Imagem, r: Ret) {
        let (x0, y0) = ((r.x * self.escala).round(), (r.y * self.escala).round());
        self.varrer(ret(x0, y0, i.w as f32, i.h as f32), |p, x, y| {
            *p = i.pontos[(y - y0) as usize * i.w + (x - x0) as usize];
        });
    }

    /// Uma linha grossa de pontas redondas. Serve para os ícones.
    pub fn traco(&mut self, a: (f32, f32), b: (f32, f32), grossura: f32, cor: Cor) {
        self.linha(a, b, grossura, |p, c| misturar(p, cor, c));
    }

    /// Um pedaço de risco. Onde dois se cruzam fica o mais forte, sem somar: um risco
    /// transparente sai com o mesmo tom do começo ao fim.
    pub fn risco(&mut self, r: &Pedaco) {
        self.linha(r.a, r.b, r.grossura, |p, c| {
            let mut novo = 0;
            misturar(&mut novo, r.cor, c);
            if novo >> 24 >= *p >> 24 {
                *p = novo;
            }
        });
    }

    fn linha(&mut self, a: (f32, f32), b: (f32, f32), grossura: f32, f: impl Fn(&mut u32, f32)) {
        let e = self.escala;
        let (ax, ay, bx, by, g) = (a.0 * e, a.1 * e, b.0 * e, b.1 * e, grossura * e / 2.0);
        let (vx, vy) = (bx - ax, by - ay);
        let c = (vx * vx + vy * vy).max(1e-6);
        let r = ret(ax.min(bx), ay.min(by), vx.abs(), vy.abs()).menor(-g - 1.0);
        self.varrer(r, |p, x, y| {
            let t = (((x - ax) * vx + (y - ay) * vy) / c).clamp(0.0, 1.0);
            let d = (x - ax - t * vx).hypot(y - ay - t * vy);
            f(p, (g + 0.5 - d).clamp(0.0, 1.0));
        });
    }

    /// Preenche o que ainda está transparente.
    pub fn fundo(&mut self, cor: Cor) {
        self.varrer(self.corte, |p, _, _| por_baixo(p, cor));
    }

    /// Uma imagem do tamanho da tela, por baixo do que já existe.
    pub fn imagem_por_baixo(&mut self, i: &Imagem) {
        self.varrer(self.corte, |p, x, y| por_baixo(p, i.pontos[y as usize * i.w + x as usize]));
    }

    /// O fundo de quadro: branco, com uma grade leve.
    pub fn grade(&mut self) {
        let e = self.escala;
        let linha = |v: f32| (v / e) as u32 % 40 == 39 && ((v - 1.0) / e) as u32 % 40 != 39;
        self.varrer(self.corte, |p, x, y| {
            por_baixo(p, opaca(if linha(x) || linha(y) { 0xDDE4EC } else { 0xFF_FFFF }));
        });
    }

    /// Cobre `r` com os quadrados de `m`, que representa a tela toda. Sem imagem, fica cinza.
    pub fn mosaico(&mut self, r: Ret, m: Option<&Imagem>) {
        let (w, h, e) = (self.w as f32, self.h as f32, self.escala);
        self.varrer(ret(r.x * e, r.y * e, r.w * e, r.h * e), |p, x, y| {
            por_baixo(p, m.map_or(opaca(0x77767B), |m| {
                let (x, y) = ((x / w * m.w as f32) as usize, (y / h * m.h as f32) as usize);
                m.pontos[y.min(m.h - 1) * m.w + x.min(m.w - 1)]
            }));
        });
    }

    /// Escreve uma linha. `y` é a linha de base. Devolve a largura.
    #[allow(clippy::too_many_arguments)]
    pub fn texto(&mut self, f: &mut Fonte, t: &str, x: f32, y: f32, px: f32, cor: Cor, lado: Lado) -> f32 {
        let e = self.escala;
        let largura = f.largura(t, px);
        let mut x = match lado {
            Lado::Esquerda => x,
            Lado::Meio => x - largura / 2.0,
            Lado::Direita => x - largura,
        } * e;
        let base = (y * e).round();
        for c in t.chars() {
            let l = f.letra(c, px * e);
            let (lx, ly) = (x.round() + l.x as f32, base + l.y as f32);
            self.varrer(ret(lx, ly, l.w as f32, l.h as f32), |p, px, py| {
                let i = (py - ly) as usize * l.w + (px - lx) as usize;
                misturar(p, cor, l.pontos[i] as f32 / 255.0);
            });
            x += f.avanco(c, px * e);
        }
        largura
    }
}

/// Raio do efeito, em pontos da tela, para um tamanho de 0 a 100.
pub fn raio(tamanho: u8) -> f32 {
    55.0 + 2.0 * tamanho as f32
}

fn raio_do_laser(r: f32, proporcao: f32) -> f32 {
    ((8.0 + r / proporcao / 6.0) * proporcao).max(6.0)
}

fn meia_caixa(r: f32) -> (f32, f32) {
    (r * 1.6, r * 0.9)
}

/// O pedaço da tela que um efeito em (x, y) pode mudar.
pub fn alcance(efeito: u8, x: f32, y: f32, r: f32) -> Ret {
    const LONGE: f32 = 1e5; // de um lado ao outro da tela
    let (lx, ly) = match efeito {
        HOLOFOTE | LUPA | DESFOQUE => (r, r),
        FAIXA => (LONGE, r * 0.6),
        CORTINA => (LONGE, 2.0),
        CAIXA => meia_caixa(r),
        ANEL => (r * 1.2, r * 1.2),
        _ => (raio_do_laser(r, 1.0), raio_do_laser(r, 1.0)),
    };
    ret(x - lx - 3.0, y - ly - 3.0, 2.0 * lx + 6.0, 2.0 * ly + 6.0)
}

/// A onda que sai do anel. `k` vai de 0 a 1.
pub fn onda(t: &mut Tela, cor: u32, (x, y): (f32, f32), r: f32, k: f32) {
    let r = r * (0.5 + 0.7 * k);
    t.borda(ret(x - r, y - r, 2.0 * r, 2.0 * r), r, 6.0 * (1.0 - k) + 1.0, com_alfa(cor, 0.9 * (1.0 - k)));
}

/// Desenha o efeito em volta de (x, y). `foto` cobre a tela toda: é o que a lupa
/// aumenta ou, já desfocada, o que o holofote com desfoque mostra em volta.
/// `proporcao` encolhe os detalhes na prévia.
#[allow(clippy::too_many_arguments)]
pub fn efeito(t: &mut Tela, c: &Config, qual: u8, centro: Option<(f32, f32)>, r: f32, foto: Option<&Imagem>, proporcao: f32) {
    let e = t.escala;
    let toda = t.corte;
    let escuro = com_alfa(0, c.escuridao as f32 / 100.0);
    let Some((x, y)) = centro else {
        match (qual, foto) {
            (DESFOQUE, Some(f)) => {
                let (fx, fy) = (f.w as f32 / t.w as f32, f.h as f32 / t.h as f32);
                t.varrer(toda, |p, x, y| misturar(p, f.em(x * fx, y * fy), 1.0));
            }
            (HOLOFOTE | CAIXA | FAIXA | DESFOQUE, _) => t.varrer(toda, |p, _, _| misturar(p, escuro, 1.0)),
            _ => {}
        }
        return;
    };
    let (x, y, re) = (x * e, y * e, r * e);
    match qual {
        HOLOFOTE => t.varrer(toda, |p, px, py| {
            misturar(p, escuro, ((px - x).hypot(py - y) - re + 0.5).clamp(0.0, 1.0));
        }),
        FAIXA => t.varrer(toda, |p, _, py| {
            misturar(p, escuro, ((py - y).abs() - re * 0.6 + 0.5).clamp(0.0, 1.0));
        }),
        // O que está abaixo só aparece quando o ponteiro desce, então nada pode vazar.
        CORTINA => t.varrer(toda, |p, _, py| {
            let perto = ((py - y) / (2.0 * e)).clamp(0.0, 1.0);
            misturar(p, opaca(if perto < 1.0 { 0x5A5A66 } else { 0x15151A }), (py - y + 0.5).clamp(0.0, 1.0));
        }),
        CAIXA => {
            let (lx, ly) = meia_caixa(re);
            let canto = 18.0 * proporcao * e;
            t.varrer(toda, |p, px, py| {
                misturar(p, escuro, (ate_a_caixa(px - x, py - y, lx, ly, canto) + 0.5).clamp(0.0, 1.0));
            });
            if c.contorno {
                let (x, y, lx, ly) = (x / e, y / e, lx / e, ly / e);
                t.borda(ret(x - lx, y - ly, 2.0 * lx, 2.0 * ly), 18.0 * proporcao, 2.0, 0xB0FF_FFFF);
            }
        }
        DESFOQUE => {
            // Sem a foto, fica como o holofote comum.
            let Some(f) = foto.filter(|f| f.w > 0) else {
                return efeito(t, c, HOLOFOTE, centro, r, None, proporcao);
            };
            let (fx, fy) = (f.w as f32 / t.w as f32, f.h as f32 / t.h as f32);
            let macio = 12.0 * proporcao * e;
            t.varrer(toda, |p, px, py| {
                let fora = (((px - x).hypot(py - y) - re) / macio + 1.0).clamp(0.0, 1.0);
                if fora > 0.0 {
                    misturar(p, f.em(px * fx, py * fy), fora);
                }
            });
        }
        ANEL => {
            let (x, y, r) = (x / e, y / e, r * 0.5);
            let lado = ret(x - r, y - r, 2.0 * r, 2.0 * r);
            t.borda(lado.menor(-1.0), r, (8.0 * proporcao).max(2.0), com_alfa(0, 0.25));
            t.borda(lado, r, (6.0 * proporcao).max(1.5), opaca(c.cor));
        }
        TINTA => {
            let g = crate::tinta::grossura(TINTA, c.tamanho) * proporcao.max(0.6) / 2.0 + 1.0;
            let (x, y) = (x / e, y / e);
            t.caixa(ret(x - g, y - g, 2.0 * g, 2.0 * g), g, opaca(c.cor));
        }
        LUPA => {
            let Some(foto) = foto.filter(|f| f.w > 0) else { return };
            let (fx, fy) = (foto.w as f32 / t.w as f32, foto.h as f32 / t.h as f32);
            t.varrer(ret(x - re - 1.0, y - re - 1.0, 2.0 * re + 2.0, 2.0 * re + 2.0), |p, px, py| {
                let dentro = (re - (px - x).hypot(py - y) + 0.5).clamp(0.0, 1.0);
                if dentro > 0.0 {
                    let cor = foto.em((x + (px - x) / c.zoom) * fx, (y + (py - y) / c.zoom) * fy);
                    misturar(p, cor, dentro);
                }
            });
            let (x, y) = (x / e, y / e);
            t.borda(ret(x - r, y - r, 2.0 * r, 2.0 * r), r, (4.0 * proporcao).max(2.0), opaca(0x77767B));
        }
        _ => {
            let rl = raio_do_laser(r, proporcao) * e;
            t.varrer(ret(x - rl, y - rl, 2.0 * rl, 2.0 * rl), |p, px, py| {
                let d = (px - x).hypot(py - y) / rl;
                // Miolo branco, cor cheia e um brilho que some.
                let branco = (1.0 - d / 0.22).max(0.0);
                let a = match d {
                    d if d < 0.22 => 1.0,
                    d if d < 0.42 => 1.0 - (d - 0.22) / 0.20 * 0.45,
                    d => 0.55 * (1.0 - (d - 0.42) / 0.58).max(0.0),
                };
                misturar(p, opaca(c.cor), a);
                misturar(p, opaca(0xFF_FFFF), branco);
            });
        }
    }
}
