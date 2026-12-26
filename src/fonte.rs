//! Lê as letras de uma fonte TrueType e as transforma em pontos.
//! Só o necessário para as fontes que vão dentro do programa.

use std::collections::HashMap;

/// Uma letra pronta: cobertura de 0 a 255 e onde ela fica em relação à linha de base.
pub struct Letra {
    pub x: i32,
    pub y: i32,
    pub w: usize,
    pub h: usize,
    pub pontos: Vec<u8>,
}

pub struct Fonte {
    d: &'static [u8],
    glyf: usize,
    loca: usize,
    loca_longa: bool,
    hmtx: usize,
    n_hmtx: usize,
    por_em: f32,
    /// Posição de cada letra na fonte.
    mapa: HashMap<char, u16>,
    /// Letras já desenhadas, por letra e tamanho.
    prontas: HashMap<(char, u32), Letra>,
}

type Ponto = (f32, f32);

fn u16_em(d: &[u8], i: usize) -> usize {
    d.get(i..i + 2).map_or(0, |b| (b[0] as usize) << 8 | b[1] as usize)
}

fn i16_em(d: &[u8], i: usize) -> f32 {
    u16_em(d, i) as u16 as i16 as f32
}

fn u32_em(d: &[u8], i: usize) -> usize {
    u16_em(d, i) << 16 | u16_em(d, i + 2)
}

impl Fonte {
    pub fn nova(d: &'static [u8]) -> Self {
        let tabela = |nome: &[u8]| {
            (0..u16_em(d, 4))
                .map(|i| 12 + i * 16)
                .find(|i| d.get(*i..*i + 4) == Some(nome))
                .map_or(0, |i| u32_em(d, i + 8))
        };
        let head = tabela(b"head");
        let mut mapa = HashMap::new();
        let cmap = tabela(b"cmap");
        for i in 0..u16_em(d, cmap + 2) {
            let t = cmap + u32_em(d, cmap + 8 + i * 8);
            if u16_em(d, t) != 4 {
                continue;
            }
            let n = u16_em(d, t + 6); // o dobro do número de trechos
            for s in (0..n).step_by(2) {
                let fim = u16_em(d, t + 14 + s);
                let inicio = u16_em(d, t + 16 + n + s);
                let delta = u16_em(d, t + 16 + 2 * n + s);
                let onde = t + 16 + 3 * n + s;
                let desvio = u16_em(d, onde);
                for c in inicio..=fim.min(0xFFFE) {
                    let mut g = c;
                    if desvio != 0 {
                        g = u16_em(d, onde + desvio + 2 * (c - inicio));
                    }
                    if let (Some(c), true) = (char::from_u32(c as u32), g != 0) {
                        mapa.insert(c, (g + delta) as u16);
                    }
                }
            }
        }
        Fonte {
            d,
            glyf: tabela(b"glyf"),
            loca: tabela(b"loca"),
            loca_longa: u16_em(d, head + 50) != 0,
            hmtx: tabela(b"hmtx"),
            n_hmtx: u16_em(d, tabela(b"hhea") + 34).max(1),
            por_em: u16_em(d, head + 18).max(1) as f32,
            mapa,
            prontas: HashMap::new(),
        }
    }

    pub fn tem(&self, c: char) -> bool {
        self.mapa.contains_key(&c)
    }

    fn glifo(&self, c: char) -> u16 {
        self.mapa.get(&c).copied().unwrap_or(0)
    }

    pub fn avanco(&self, c: char, px: f32) -> f32 {
        let i = (self.glifo(c) as usize).min(self.n_hmtx - 1);
        u16_em(self.d, self.hmtx + i * 4) as f32 * px / self.por_em
    }

    pub fn largura(&self, texto: &str, px: f32) -> f32 {
        texto.chars().map(|c| self.avanco(c, px)).sum()
    }

    /// Contornos do glifo, já como sequências de retas, em unidades da fonte.
    fn contornos(&self, glifo: u16, nivel: u8) -> Vec<Vec<Ponto>> {
        let d = self.d;
        let onde = |i: usize| match self.loca_longa {
            true => u32_em(d, self.loca + i * 4),
            false => u16_em(d, self.loca + i * 2) * 2,
        };
        let (a, b) = (onde(glifo as usize), onde(glifo as usize + 1));
        if a >= b || nivel > 4 {
            return vec![];
        }
        let g = self.glyf + a;
        let n = i16_em(d, g);
        if n < 0.0 {
            return self.composto(g + 10, nivel);
        }
        let n = n as usize;
        let fins: Vec<_> = (0..n).map(|i| u16_em(d, g + 10 + i * 2)).collect();
        let total = fins.last().map_or(0, |f| f + 1);
        let mut i = g + 10 + n * 2;
        i += 2 + u16_em(d, i);
        let byte = |i: usize| d.get(i).copied().unwrap_or(0);
        let mut marcas = vec![];
        while marcas.len() < total {
            let m = byte(i);
            i += 1;
            marcas.push(m);
            if m & 8 != 0 {
                marcas.extend(std::iter::repeat_n(m, byte(i) as usize));
                i += 1;
            }
        }
        let mut eixo = |curto: u8, igual: u8| {
            let mut v = 0.0;
            marcas[..total]
                .iter()
                .map(|m| {
                    if m & curto != 0 {
                        let x = byte(i) as f32;
                        i += 1;
                        v += if m & igual != 0 { x } else { -x };
                    } else if m & igual == 0 {
                        v += i16_em(d, i);
                        i += 2;
                    }
                    v
                })
                .collect::<Vec<f32>>()
        };
        let xs = eixo(2, 16);
        let ys = eixo(4, 32);
        let mut inicio = 0;
        let mut saida = vec![];
        for fim in fins {
            let pts: Vec<_> = (inicio..=fim).map(|i| (xs[i], ys[i], marcas[i] & 1 != 0)).collect();
            inicio = fim + 1;
            saida.push(em_retas(&pts));
        }
        saida
    }

    /// Letra feita de outras, como "ã" = "a" + "~".
    fn composto(&self, mut i: usize, nivel: u8) -> Vec<Vec<Ponto>> {
        let d = self.d;
        let mut saida = vec![];
        loop {
            let m = u16_em(d, i);
            let parte = u16_em(d, i + 2) as u16;
            i += 4;
            let (dx, dy) = if m & 1 != 0 {
                i += 4;
                (i16_em(d, i - 4), i16_em(d, i - 2))
            } else {
                i += 2;
                (d[i - 2] as i8 as f32, d[i - 1] as i8 as f32)
            };
            let f = |i| i16_em(d, i) / 16384.0;
            let (mut a, mut b, mut c, mut e) = (1.0, 0.0, 0.0, 1.0);
            if m & 8 != 0 {
                a = f(i);
                e = a;
                i += 2;
            } else if m & 0x40 != 0 {
                (a, e) = (f(i), f(i + 2));
                i += 4;
            } else if m & 0x80 != 0 {
                (a, b, c, e) = (f(i), f(i + 2), f(i + 4), f(i + 6));
                i += 8;
            }
            for mut cont in self.contornos(parte, nivel + 1) {
                for p in &mut cont {
                    *p = (a * p.0 + c * p.1 + dx, b * p.0 + e * p.1 + dy);
                }
                saida.push(cont);
            }
            if m & 0x20 == 0 {
                return saida;
            }
        }
    }

    pub fn letra(&mut self, c: char, px: f32) -> &Letra {
        let chave = (c, (px * 8.0) as u32);
        if !self.prontas.contains_key(&chave) {
            let e = px / self.por_em;
            let mut cont = self.contornos(self.glifo(c), 0);
            for p in cont.iter_mut().flatten() {
                *p = (p.0 * e, -p.1 * e);
            }
            self.prontas.insert(chave, preencher(&cont));
        }
        &self.prontas[&chave]
    }
}

/// Troca as curvas de um contorno por retas curtas e fecha o contorno.
fn em_retas(pts: &[(f32, f32, bool)]) -> Vec<Ponto> {
    let meio = |a: Ponto, b: Ponto| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    let Some(ult) = pts.last() else { return vec![] };
    let prim = pts[0];
    let comeco = match (prim.2, ult.2) {
        (true, _) => (prim.0, prim.1),
        (_, true) => (ult.0, ult.1),
        _ => meio((prim.0, prim.1), (ult.0, ult.1)),
    };
    let mut saida = vec![comeco];
    let mut atual = comeco;
    let mut apoio: Option<Ponto> = None;
    let mut curva = |de: Ponto, c: Ponto, ate: Ponto| {
        for k in 1..=6 {
            let t = k as f32 / 6.0;
            let u = 1.0 - t;
            saida.push((
                u * u * de.0 + 2.0 * u * t * c.0 + t * t * ate.0,
                u * u * de.1 + 2.0 * u * t * c.1 + t * t * ate.1,
            ));
        }
    };
    for (x, y, na_linha) in pts.iter().copied().chain([(comeco.0, comeco.1, true)]) {
        let p = (x, y);
        let ate = match (apoio, na_linha) {
            (None, true) => {
                curva(atual, meio(atual, p), p);
                p
            }
            (None, false) => atual,
            (Some(c), true) => {
                curva(atual, c, p);
                p
            }
            (Some(c), false) => {
                curva(atual, c, meio(c, p));
                meio(c, p)
            }
        };
        atual = ate;
        apoio = (!na_linha).then_some(p);
    }
    saida
}

/// Pinta o lado de dentro dos contornos, com bordas suaves.
fn preencher(cont: &[Vec<Ponto>]) -> Letra {
    let todos = || cont.iter().flatten();
    if todos().next().is_none() {
        return Letra { x: 0, y: 0, w: 0, h: 0, pontos: vec![] };
    }
    let x0 = todos().fold(f32::MAX, |m, p| m.min(p.0)).floor();
    let y0 = todos().fold(f32::MAX, |m, p| m.min(p.1)).floor();
    let w = (todos().fold(f32::MIN, |m, p| m.max(p.0)) - x0).ceil() as usize + 1;
    let h = (todos().fold(f32::MIN, |m, p| m.max(p.1)) - y0).ceil() as usize + 1;
    // Cada reta soma, em cada linha, quanto muda a cobertura dali para a direita.
    let mut soma = vec![0f32; w * h + 2];
    for c in cont {
        for r in c.windows(2) {
            let (a, b) = ((r[0].0 - x0, r[0].1 - y0), (r[1].0 - x0, r[1].1 - y0));
            if a.1 == b.1 {
                continue;
            }
            let (sinal, a, b) = if a.1 < b.1 { (1.0, a, b) } else { (-1.0, b, a) };
            let dx = (b.0 - a.0) / (b.1 - a.1);
            for y in a.1 as usize..(b.1.ceil() as usize).min(h) {
                let (t, u) = (a.1.max(y as f32), b.1.min(y as f32 + 1.0));
                if u <= t {
                    continue;
                }
                let (xa, xb) = (a.0 + (t - a.1) * dx, a.0 + (u - a.1) * dx);
                let (e, d) = (xa.min(xb).max(0.0), xa.max(xb).max(0.0));
                let alt = sinal * (u - t);
                let (ie, id) = (e as usize, d.ceil() as usize);
                if id <= ie + 1 {
                    let f = (e + d) / 2.0 - ie as f32;
                    soma[y * w + ie] += alt * (1.0 - f);
                    soma[y * w + ie + 1] += alt * f;
                } else {
                    // Atravessa várias colunas: reparte pela área em cada uma.
                    let mut antes = 0.0;
                    let area = |x: f32| {
                        // Área à esquerda de x debaixo da reta, por unidade de altura.
                        let v = (x - e).clamp(0.0, d - e);
                        v * v / (2.0 * (d - e)) + (x - d).max(0.0)
                    };
                    for i in ie..=id {
                        let cob = area(i as f32 + 1.0) - area(i as f32);
                        if y * w + i < soma.len() {
                            soma[y * w + i] += alt * (cob - antes);
                        }
                        antes = cob;
                    }
                }
            }
        }
    }
    let mut pontos = vec![0; w * h];
    for y in 0..h {
        let mut s = 0.0;
        for x in 0..w {
            s += soma[y * w + x];
            pontos[y * w + x] = (f32::abs(s).min(1.0) * 255.0 + 0.5) as u8;
        }
    }
    Letra { x: x0 as i32, y: y0 as i32, w, h, pontos }
}
