//! Desenha formas, letras e os três efeitos numa imagem na memória.

use crate::config::Config;
use crate::controle::{HOLOFOTE, LUPA};
use crate::fonte::Fonte;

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

#[derive(Clone, Default)]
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
            let (dx, dy) = ((x - mx).abs() - lx + raio, (y - my).abs() - ly + raio);
            let d = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - raio;
            misturar(p, cor, (0.5 - d).clamp(0.0, 1.0));
        });
    }

    pub fn borda(&mut self, r: Ret, raio: f32, grossura: f32, cor: Cor) {
        let e = self.escala;
        let (mx, my) = ((r.x + r.w / 2.0) * e, (r.y + r.h / 2.0) * e);
        let (lx, ly) = (r.w / 2.0 * e, r.h / 2.0 * e);
        let (raio, g) = ((raio * e).min(lx).min(ly), grossura * e / 2.0);
        self.varrer(ret(mx - lx - 1.0, my - ly - 1.0, 2.0 * lx + 2.0, 2.0 * ly + 2.0), |p, x, y| {
            let (dx, dy) = ((x - mx).abs() - lx + raio, (y - my).abs() - ly + raio);
            let d = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - raio + g;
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
        let e = self.escala;
        let (ax, ay, bx, by, g) = (a.0 * e, a.1 * e, b.0 * e, b.1 * e, grossura * e / 2.0);
        let (vx, vy) = (bx - ax, by - ay);
        let c = (vx * vx + vy * vy).max(1e-6);
        let r = ret(ax.min(bx), ay.min(by), vx.abs(), vy.abs()).menor(-g - 1.0);
        self.varrer(r, |p, x, y| {
            let t = (((x - ax) * vx + (y - ay) * vy) / c).clamp(0.0, 1.0);
            let d = (x - ax - t * vx).hypot(y - ay - t * vy);
            misturar(p, cor, (g + 0.5 - d).clamp(0.0, 1.0));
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

/// O pedaço da tela que um efeito em (x, y) pode mudar.
pub fn alcance(efeito: u8, x: f32, y: f32, r: f32) -> Ret {
    let r = if efeito > LUPA { raio_do_laser(r, 1.0) } else { r } + 3.0;
    ret(x - r, y - r, 2.0 * r, 2.0 * r)
}

/// Desenha o efeito em volta de (x, y). `foto` é o que a lupa aumenta e cobre a tela toda.
/// `proporcao` encolhe os detalhes na prévia.
#[allow(clippy::too_many_arguments)]
pub fn efeito(t: &mut Tela, c: &Config, qual: u8, centro: Option<(f32, f32)>, r: f32, foto: Option<&Imagem>, proporcao: f32) {
    let e = t.escala;
    let toda = t.corte;
    let escuro = com_alfa(0, c.escuridao as f32 / 100.0);
    let Some((x, y)) = centro else {
        if qual == HOLOFOTE {
            t.varrer(toda, |p, _, _| misturar(p, escuro, 1.0));
        }
        return;
    };
    let (x, y, re) = (x * e, y * e, r * e);
    match qual {
        HOLOFOTE => t.varrer(toda, |p, px, py| {
            misturar(p, escuro, ((px - x).hypot(py - y) - re + 0.5).clamp(0.0, 1.0));
        }),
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
