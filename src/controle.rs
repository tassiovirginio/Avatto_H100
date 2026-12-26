//! O que cada botão faz. Recebe mensagens e devolve respostas, sem tocar na tela.

use crate::protocolo as p;
use std::time::{Duration, Instant};

pub const HOLOFOTE: u8 = 0;
pub const LUPA: u8 = 1;
pub const LASER: u8 = 2;
pub const FAIXA: u8 = 3;
pub const RASTRO: u8 = 4;
pub const TINTA: u8 = 5;
pub const CAIXA: u8 = 6;
pub const DESFOQUE: u8 = 7;
pub const ANEL: u8 = 8;
pub const CORTINA: u8 = 9;
/// Os efeitos do ponteiro, na ordem do clique duplo. O número é o guardado nas preferências.
pub const EFEITOS: [&str; 10] = [
    "Holofote", "Lupa", "Laser", "Faixa de leitura", "Laser com rastro", "Tinta que some",
    "Holofote retangular", "Holofote com desfoque", "Anel de destaque", "Cortina",
];
/// Todos os efeitos do ponteiro marcados: um bit para cada.
pub const TODOS: u16 = (1 << EFEITOS.len()) - 1;

/// Efeitos de tela, ligados por atalho, pelo ícone ou pela janela.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Apoio {
    Marcar,
    Quadro,
    Branca,
    Contagem,
    Borrao,
}

pub const APOIOS: [Apoio; 5] =
    [Apoio::Marcar, Apoio::Quadro, Apoio::Branca, Apoio::Contagem, Apoio::Borrao];
pub const TODOS_OS_APOIOS: u8 = (1 << APOIOS.len()) - 1;

impl Apoio {
    pub fn nome(self) -> &'static str {
        match self {
            Apoio::Marcar => "Marca-texto",
            Apoio::Quadro => "Quadro branco",
            Apoio::Branca => "Tela branca",
            Apoio::Contagem => "Contagem da pausa",
            Apoio::Borrao => "Borrão de privacidade",
        }
    }

    /// O nome em `--fazer` e nas preferências.
    pub fn funcao(self) -> &'static str {
        match self {
            Apoio::Marcar => "marcar",
            Apoio::Quadro => "quadro",
            Apoio::Branca => "branca",
            Apoio::Contagem => "contagem",
            Apoio::Borrao => "borrao",
        }
    }

    pub fn bit(self) -> u8 {
        1 << self as u8
    }

    /// Segurar o círculo ou o botão do mouse desenha, em vez de abrir o efeito do ponteiro.
    pub fn desenha(self) -> bool {
        matches!(self, Apoio::Marcar | Apoio::Quadro | Apoio::Borrao)
    }
}

/// O próximo efeito marcado depois de `atual`. Sem nenhum marcado, fica no mesmo.
pub fn proximo_efeito(marcados: u16, atual: u8) -> u8 {
    let n = EFEITOS.len() as u8;
    (1..=n).map(|i| (atual + i) % n).find(|e| marcados >> e & 1 == 1).unwrap_or(atual)
}

/// O aparelho só conhece três efeitos: manda o mais parecido.
fn no_aparelho(efeito: u8) -> u8 {
    match efeito {
        LUPA => LUPA,
        LASER | RASTRO | TINTA => LASER,
        _ => HOLOFOTE,
    }
}

/// Tempo sem mensagem até considerar o passador desligado.
const SEM_SINAL: Duration = Duration::from_secs(3);
/// Tempo até o aviso de receptor esquecido.
const ESPERA_PERDA: Duration = Duration::from_secs(20);
const REPETE_PERDA: Duration = Duration::from_secs(3);
pub const ALARME_MAXIMO: u8 = 199;

pub type Resposta = [u8; p::TAMANHO_SAIDA];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Evento {
    /// Efeito ou tamanho mudou pelo aparelho e deve ser guardado.
    Ajuste,
    Bateria,
    Perda,
    Fim,
}

pub struct Controle {
    pub efeito: u8,
    /// Um bit para cada efeito que entra no clique duplo.
    pub marcados: u16,
    pub tamanho: u8,
    pub velocidade: u8,
    pub antiperda: bool,
    pub aberto: bool,
    pub fixo: bool,
    pub preta: bool,
    pub apoio: Option<Apoio>,
    pub bateria_fraca: bool,
    pub vibrar: bool,
    pub receptor: bool,
    pub online: bool,
    /// O que aconteceu desde a última olhada de quem usa o controle.
    pub eventos: Vec<Evento>,
    fim: Option<Instant>,
    ultimos: Option<u8>,
    visto: Option<Instant>,
    /// Quando tocar o próximo aviso de receptor esquecido.
    proximo_bipe: Option<Instant>,
    mascara: u8,
}

impl Default for Controle {
    fn default() -> Self {
        Controle {
            efeito: HOLOFOTE, marcados: TODOS, tamanho: 40, velocidade: 50, antiperda: false, aberto: false,
            fixo: false, preta: false, apoio: None, bateria_fraca: false, vibrar: false, receptor: false,
            online: false, eventos: vec![], fim: None, ultimos: None, visto: None,
            proximo_bipe: None, mascara: 0x21,
        }
    }
}

impl Controle {
    /// Trata uma mensagem do receptor e devolve a resposta a enviar, se houver.
    pub fn receber(&mut self, dados: &[u8], agora: Instant) -> Option<Resposta> {
        let e = p::ler_entrada(dados)?;
        self.visto = Some(agora);
        self.proximo_bipe = None;
        if !self.online {
            self.online = true;
            self.ultimos = None;
        }
        match e.tipo {
            p::CHAMADA => Some(self.resposta(agora)),
            p::TELA_PRETA => {
                let estava_fixo = self.fixo;
                self.alternar_preta();
                estava_fixo.then(|| self.resposta(agora))
            }
            _ if self.ultimos == Some(e.botoes) => None,
            _ => {
                self.ultimos = Some(e.botoes);
                self.botoes(e.botoes, agora)
            }
        }
    }

    fn botoes(&mut self, b: u8, agora: Instant) -> Option<Resposta> {
        if b & p::PROXIMO_EFEITO != 0 {
            self.efeito = proximo_efeito(self.marcados, self.efeito);
            self.eventos.push(Evento::Ajuste);
        }
        let fraca = b & p::BATERIA_FRACA != 0;
        if fraca != self.bateria_fraca {
            self.bateria_fraca = fraca;
            self.eventos.push(Evento::Bateria);
        }
        if b & p::VIBROU != 0 {
            self.vibrar = false;
        }
        if b & (p::AUMENTAR | p::DIMINUIR) != 0 {
            self.tamanho = if b & p::AUMENTAR != 0 {
                (self.tamanho + 2).min(100)
            } else {
                self.tamanho.saturating_sub(2)
            };
            self.eventos.push(Evento::Ajuste);
        }

        let estava_fixo = self.fixo;
        if b & p::FIXAR != 0 {
            let solto = matches!(self.efeito, LASER | RASTRO | TINTA) || self.apoio.is_some();
            if self.aberto && !solto {
                self.fixo = true;
            } else {
                self.fechar();
            }
        } else if b & p::SEGURANDO != 0 {
            self.preta = false;
            if self.apoio == Some(Apoio::Branca) {
                self.apoio = None;
            }
            self.fixo = false;
            self.aberto = true;
        } else {
            self.fechar();
        }
        (self.fixo != estava_fixo).then(|| self.resposta(agora))
    }

    pub fn resposta(&mut self, agora: Instant) -> Resposta {
        // O programa oficial usa um número qualquer que muda a cada envio.
        self.mascara = self.mascara.wrapping_mul(5).wrapping_add(0x3B);
        let s = p::Saida {
            vibrar: self.vibrar,
            alarme: self.fim.is_some(),
            efeito: no_aparelho(self.efeito),
            fixo: self.fixo,
            minutos: self.minutos_restantes(agora),
            velocidade: self.velocidade,
        };
        p::montar_saida(s, self.mascara)
    }

    /// O efeito do ponteiro escolhido, se estiver marcado.
    pub fn escolhido(&self) -> Option<u8> {
        (self.marcados >> self.efeito & 1 == 1).then_some(self.efeito)
    }

    /// Tela preta. Com um efeito de tela aberto, só sai dele.
    pub fn alternar_preta(&mut self) {
        self.fechar();
        self.preta = self.apoio.take().is_none() && !self.preta;
    }

    pub fn alternar_apoio(&mut self, a: Apoio) {
        self.fechar();
        self.preta = false;
        self.apoio = (self.apoio != Some(a)).then_some(a);
    }

    fn fechar(&mut self) {
        self.aberto = false;
        self.fixo = false;
    }

    /// O ponteiro andou depois de fixar. Devolve a resposta a enviar.
    pub fn soltar_fixo(&mut self, agora: Instant) -> Option<Resposta> {
        self.fixo.then(|| {
            self.fechar();
            self.resposta(agora)
        })
    }

    // Tempo

    pub fn iniciar_alarme(&mut self, minutos: u8, agora: Instant) {
        let m = minutos.clamp(1, ALARME_MAXIMO) as u64;
        self.fim = Some(agora + Duration::from_secs(m * 60));
        self.vibrar = false;
    }

    pub fn parar_alarme(&mut self) {
        self.fim = None;
        self.vibrar = false;
    }

    pub fn alarme_ligado(&self) -> bool {
        self.fim.is_some()
    }

    /// Arredonda para cima, para a contagem começar no valor cheio.
    pub fn segundos_restantes(&self, agora: Instant) -> u64 {
        self.fim.map_or(0, |f| f.saturating_duration_since(agora).as_millis().div_ceil(1000) as u64)
    }

    pub fn minutos_restantes(&self, agora: Instant) -> u8 {
        self.segundos_restantes(agora).div_ceil(60) as u8
    }

    // Conexão

    pub fn receptor_presente(&mut self, presente: bool) {
        if self.receptor && !presente {
            self.desligar();
            self.proximo_bipe = None;
        }
        self.receptor = presente;
    }

    fn desligar(&mut self) {
        self.visto = None;
        self.online = false;
        self.bateria_fraca = false;
        self.fechar();
    }

    /// Chamado algumas vezes por segundo. Devolve a resposta a enviar, se houver.
    pub fn passo(&mut self, agora: Instant) -> Option<Resposta> {
        if let Some(v) = self.visto.filter(|v| agora.duration_since(*v) > SEM_SINAL) {
            self.desligar();
            self.proximo_bipe = Some(v + ESPERA_PERDA);
        }
        if self.antiperda && self.proximo_bipe.is_some_and(|b| agora >= b) {
            self.proximo_bipe = Some(agora + REPETE_PERDA);
            self.eventos.push(Evento::Perda);
        }
        if self.fim.is_some_and(|f| agora >= f) {
            self.fim = None;
            self.vibrar = true;
            self.eventos.push(Evento::Fim);
            return Some(self.resposta(agora));
        }
        None
    }
}
