//! O ícone na bandeja da barra (Waybar, DankMaterialShell e outras) e o menu dele.
//! O ícone segue o StatusNotifierItem e o menu, o com.canonical.dbusmenu.

use crate::dbus::{qualquer, s, tabela, Barramento, Mensagem, CHAMADA, ERRO, RESPOSTA, SINAL, V};
use crate::controle::Apoio;
use crate::APP_ID;
use std::io;
use std::os::fd::RawFd;

const VIGIA: &str = "org.kde.StatusNotifierWatcher";
const ICONE: &str = "/StatusNotifierItem";
const INTERFACE_ICONE: &str = "org.kde.StatusNotifierItem";
const MENU: &str = "/MenuBar";
const INTERFACE_MENU: &str = "com.canonical.dbusmenu";
const PROPRIEDADES: &str = "org.freedesktop.DBus.Properties";
/// Tamanhos do desenho, para barras de várias alturas e telas ampliadas.
const TAMANHOS: [usize; 4] = [22, 32, 48, 64];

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

    fn atencao(&self) -> &'static str {
        if self.ligado && self.bateria_fraca { "NeedsAttention" } else { "Active" }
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

    fn itens(&self) -> Vec<(i32, String, Option<Pedido>)> {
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

    /// As características de um item do menu. O número 0 é o menu inteiro.
    fn item(&self, id: i32) -> Option<V> {
        if id == 0 {
            return Some(tabela([("children-display", s("submenu"))]));
        }
        self.itens().into_iter().find(|i| i.0 == id).map(|(_, texto, pedido)| match pedido {
            Some(_) => tabela([("label", s(&texto)), ("enabled", V::B(true)), ("visible", V::B(true))]),
            None => tabela([("type", s("separator")), ("visible", V::B(true))]),
        })
    }

    fn menu(&self, id: i32, fundo: i32) -> Option<V> {
        let filhos = if id == 0 && fundo != 0 {
            self.itens().iter().filter_map(|i| self.menu(i.0, 0)).map(qualquer).collect()
        } else {
            vec![]
        };
        Some(V::Grupo(vec![V::I(id), self.item(id)?, V::Lista("v".into(), filhos)]))
    }

    fn propriedades_do_icone(&self) -> Vec<(&'static str, V)> {
        let imagem = V::Lista("(iiay)".into(), TAMANHOS.iter().map(|n| {
            let bytes = desenho(*n, self.cor()).into_iter().flat_map(u32::to_be_bytes).collect();
            V::Grupo(vec![V::I(*n as i32), V::I(*n as i32), V::Bytes(bytes)])
        }).collect());
        let nenhuma = || V::Lista("(iiay)".into(), vec![]);
        vec![
            ("Category", s("Hardware")),
            ("Id", s("h100-apresentador")),
            ("Title", s("Apresentador H100")),
            ("Status", s(self.atencao())),
            ("WindowId", V::I(0)),
            // Sem nome: assim a barra usa o nosso desenho, que muda com o estado.
            ("IconName", s("")),
            ("IconThemePath", s("")),
            ("IconPixmap", imagem.clone()),
            ("OverlayIconName", s("")),
            ("OverlayIconPixmap", nenhuma()),
            ("AttentionIconName", s("")),
            ("AttentionIconPixmap", imagem),
            ("AttentionMovieName", s("")),
            ("ToolTip", V::Grupo(vec![s(""), nenhuma(), s("Apresentador H100"), s(&self.detalhe())])),
            ("ItemIsMenu", V::B(false)),
            ("Menu", V::O(MENU.into())),
        ]
    }

    fn propriedades(&self, interface: &str) -> Vec<(&'static str, V)> {
        match interface {
            INTERFACE_ICONE => self.propriedades_do_icone(),
            INTERFACE_MENU => vec![
                ("Version", V::U(3)),
                ("TextDirection", s("ltr")),
                ("Status", s("normal")),
                ("IconThemePath", V::Lista("s".into(), vec![])),
            ],
            _ => vec![],
        }
    }

    fn do_evento(&self, id: Option<&V>, tipo: Option<&V>) -> Option<Pedido> {
        let id = id?.inteiro()?;
        if tipo?.texto()? != "clicked" {
            return None;
        }
        self.itens().iter().find(|i| i.0 == id)?.2
    }

    /// Responde a uma chamada. None: não conhecemos o pedido.
    pub fn responder(&self, m: &Mensagem) -> Option<(Vec<V>, Vec<Pedido>)> {
        let c = &m.corpo;
        let so = |v: V| Some((vec![v], vec![]));
        match (m.interface.as_str(), m.membro.as_str()) {
            (PROPRIEDADES, "GetAll") => so(tabela(self.propriedades(c.first()?.texto()?))),
            (PROPRIEDADES, "Get") => {
                let nome = c.get(1)?.texto()?;
                let todas = self.propriedades(c.first()?.texto()?);
                so(qualquer(todas.into_iter().find(|p| p.0 == nome)?.1))
            }
            (INTERFACE_ICONE, "Activate") => Some((vec![], vec![Pedido::Abrir])),
            // O menu é a barra quem mostra. O resto não usamos.
            (INTERFACE_ICONE, "SecondaryActivate" | "ContextMenu" | "Scroll" | "ProvideXdgActivationToken") => {
                Some((vec![], vec![]))
            }
            (INTERFACE_MENU, "GetLayout") => {
                let menu = self.menu(c.first()?.inteiro()?, c.get(1)?.inteiro()?)?;
                Some((vec![V::U(0), menu], vec![]))
            }
            (INTERFACE_MENU, "GetGroupProperties") => {
                let pedidos: Vec<_> = c.first()?.itens().iter().filter_map(V::inteiro).collect();
                let itens = std::iter::once(0).chain(self.itens().into_iter().map(|i| i.0))
                    .filter(|i| pedidos.is_empty() || pedidos.contains(i))
                    .filter_map(|i| Some(V::Grupo(vec![V::I(i), self.item(i)?])));
                so(V::Lista("(ia{sv})".into(), itens.collect()))
            }
            (INTERFACE_MENU, "GetProperty") => {
                let nome = c.get(1)?.texto()?;
                self.item(c.first()?.inteiro()?)?.itens().iter().find_map(|p| match p {
                    V::Par(n, v) if n.texto() == Some(nome) => so((**v).clone()),
                    _ => None,
                })
            }
            (INTERFACE_MENU, "Event") => {
                Some((vec![], self.do_evento(c.first(), c.get(1)).into_iter().collect()))
            }
            (INTERFACE_MENU, "EventGroup") => {
                let pedidos = c.first()?.itens().iter()
                    .filter_map(|e| self.do_evento(e.itens().first(), e.itens().get(1))).collect();
                Some((vec![V::Lista("i".into(), vec![])], pedidos))
            }
            (INTERFACE_MENU, "AboutToShow") => so(V::B(false)),
            (INTERFACE_MENU, "AboutToShowGroup") => {
                let vazia = || V::Lista("i".into(), vec![]);
                Some((vec![vazia(), vazia()], vec![]))
            }
            ("org.freedesktop.DBus.Peer", "Ping") => Some((vec![], vec![])),
            _ => None,
        }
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

pub struct Bandeja {
    bus: Barramento,
    nome: String,
    estado: Estado,
    revisao: u32,
}

impl Bandeja {
    pub fn abrir() -> io::Result<Self> {
        let mut bus = Barramento::abrir()?;
        let nome = format!("{INTERFACE_ICONE}-{}-1", std::process::id());
        bus.ao_barramento("RequestName", vec![s(&nome), V::U(4)])?;
        // A barra pode abrir depois de nós ou reiniciar: o aviso chega por aqui.
        bus.ao_barramento("AddMatch", vec![s(&format!(
            "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0='{VIGIA}'"
        ))])?;
        let mut b = Bandeja { bus, nome, estado: Estado::default(), revisao: 1 };
        b.apresentar()?;
        Ok(b)
    }

    fn apresentar(&mut self) -> io::Result<()> {
        // Sem barra aberta isto dá um erro, que ignoramos: ela nos avisa quando chegar.
        self.bus.chamar(VIGIA, "/StatusNotifierWatcher", VIGIA, "RegisterStatusNotifierItem", vec![s(&self.nome)])?;
        Ok(())
    }

    pub fn fd(&self) -> RawFd {
        self.bus.fd()
    }

    pub fn mostrar(&mut self, novo: Estado) -> io::Result<()> {
        if novo == self.estado {
            return Ok(());
        }
        let antes = std::mem::replace(&mut self.estado, novo);
        let e = &self.estado;
        let (cor, atencao) = (antes.cor() != e.cor(), antes.atencao() != e.atencao());
        let (detalhe, menu) = (antes.detalhe() != e.detalhe(), antes.itens() != e.itens());
        let situacao = s(e.atencao());
        if cor {
            self.bus.sinal(ICONE, INTERFACE_ICONE, "NewIcon", vec![])?;
            self.bus.sinal(ICONE, INTERFACE_ICONE, "NewAttentionIcon", vec![])?;
        }
        if atencao {
            self.bus.sinal(ICONE, INTERFACE_ICONE, "NewStatus", vec![situacao])?;
        }
        if detalhe {
            self.bus.sinal(ICONE, INTERFACE_ICONE, "NewToolTip", vec![])?;
        }
        if menu {
            self.revisao += 1;
            self.bus.sinal(MENU, INTERFACE_MENU, "LayoutUpdated", vec![V::U(self.revisao), V::I(0)])?;
        }
        Ok(())
    }

    /// Atende a barra. Devolve o que a pessoa pediu.
    pub fn atender(&mut self) -> io::Result<Vec<Pedido>> {
        let mut pedidos = vec![];
        for m in self.bus.receber()? {
            if m.tipo == SINAL && m.membro == "NameOwnerChanged" {
                let dono = m.corpo.get(2).and_then(V::texto).unwrap_or_default();
                if m.corpo.first().and_then(V::texto) == Some(VIGIA) && !dono.is_empty() {
                    self.apresentar()?;
                }
            }
            if m.tipo != CHAMADA {
                continue;
            }
            let mut r = Mensagem {
                tipo: RESPOSTA, resposta_a: m.serie, para: m.de.clone(), sem_resposta: true,
                ..Mensagem::default()
            };
            match self.estado.responder(&m) {
                Some((mut corpo, p)) => {
                    if m.membro == "GetLayout" {
                        corpo[0] = V::U(self.revisao);
                    }
                    r.corpo = corpo;
                    pedidos.extend(p);
                }
                None => {
                    r.tipo = ERRO;
                    r.erro = "org.freedesktop.DBus.Error.UnknownMethod".into();
                    r.corpo = vec![s(&format!("{APP_ID} não conhece este pedido"))];
                }
            }
            if !m.sem_resposta {
                self.bus.enviar(r)?;
            }
        }
        Ok(pedidos)
    }
}
