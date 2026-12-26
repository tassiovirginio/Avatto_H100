//! O ícone perto do relógio ou na barra (Waybar, DankMaterialShell e outras) e o menu dele.

use crate::controle::Apoio;

#[cfg_attr(unix, path = "bandeja/linux.rs")]
#[cfg_attr(windows, path = "bandeja/windows.rs")]
mod so;
pub use so::Bandeja;

const AZUL: u32 = 0x1C63C4;
const CINZA: u32 = 0x77767B;
const LARANJA: u32 = 0xE66100;

/// O que a pessoa pediu pelo ícone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pedido {
    Abrir,
    Preta,
    Apoio(Apoio),
    Limpar,
    Tempo,
    Encerrar,
}

/// O que o ícone e o menu mostram.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Estado {
    pub situacao: String,
    pub ligado: bool,
    pub bateria_fraca: bool,
    pub preta: bool,
    /// Os efeitos de tela marcados e se estão abertos.
    pub apoios: Vec<(Apoio, bool)>,
    /// Há riscos ou borrões na tela.
    pub riscado: bool,
    /// Minutos que faltam, com o tempo correndo.
    pub faltam: Option<u8>,
    /// Minutos escolhidos para a próxima vez.
    pub minutos: u8,
}

impl Estado {
    fn cor(&self) -> u32 {
        match (self.ligado, self.bateria_fraca) {
            (true, true) => LARANJA,
            (true, false) => AZUL,
            _ => CINZA,
        }
    }

    /// O texto ao passar o mouse.
    pub fn detalhe(&self) -> String {
        let mut t = self.situacao.clone();
        if self.ligado && self.bateria_fraca {
            t += "\nBateria fraca: carregue o passador";
        }
        if let Some(n) = self.faltam {
            t += &format!("\n{} {n} min", if n == 1 { "Falta" } else { "Faltam" });
        }
        t
    }

    /// Número, texto e o que cada item do menu faz. Sem texto: uma linha.
    pub fn itens(&self) -> Vec<(i32, String, Option<Pedido>)> {
        let mut itens = vec![
            (1, "Abrir a janela".into(), Some(Pedido::Abrir)),
            (2, if self.preta { "Sair da tela preta" } else { "Tela preta" }.into(), Some(Pedido::Preta)),
        ];
        itens.extend(self.apoios.iter().map(|(a, aberto)| {
            let texto = if *aberto { format!("Sair: {}", a.nome().to_lowercase()) } else { a.nome().into() };
            (10 + *a as i32, texto, Some(Pedido::Apoio(*a)))
        }));
        if self.riscado {
            itens.push((6, "Limpar riscos".into(), Some(Pedido::Limpar)));
        }
        itens.extend([
            (3, match self.faltam {
                Some(_) => "Parar o tempo".into(),
                None => format!("Iniciar o tempo ({} min)", self.minutos),
            }, Some(Pedido::Tempo)),
            (4, String::new(), None),
            (5, "Encerrar".into(), Some(Pedido::Encerrar)),
        ]);
        itens
    }
}

/// Um quadro colorido com o círculo do holofote. Lê bem em barra clara ou escura.
pub fn desenho(n: usize, cor: u32) -> Vec<u32> {
    const PARTES: usize = 4; // cada ponto é a média de 4 × 4 amostras
    let mut r = Vec::with_capacity(n * n);
    for i in 0..n * n {
        let (mut dentro, mut claro) = (0, 0);
        for k in 0..PARTES * PARTES {
            let lugar = |i: usize, k: usize| {
                (i as f32 + (k as f32 + 0.5) / PARTES as f32) / n as f32 * 2.0 - 1.0
            };
            let (x, y) = (lugar(i % n, k % PARTES), lugar(i / n, k / PARTES));
            // Quadrado de meio lado 0,92 e cantos de raio 0,4.
            let (dx, dy) = ((x.abs() - 0.52).max(0.0), (y.abs() - 0.52).max(0.0));
            if dx * dx + dy * dy <= 0.16 {
                dentro += 1;
                claro += (x * x + y * y <= 0.25) as u32;
            }
        }
        let total = (PARTES * PARTES) as u32;
        let mistura = |tom: u32| (tom * (dentro - claro) + 255 * claro).checked_div(dentro).unwrap_or(0);
        let [_, vermelho, verde, azul] = cor.to_be_bytes().map(u32::from);
        r.push((dentro * 255 / total) << 24 | mistura(vermelho) << 16 | mistura(verde) << 8 | mistura(azul));
    }
    r
}
