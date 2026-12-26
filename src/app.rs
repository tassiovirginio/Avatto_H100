//! O serviço: junta o aparelho, a janela, os efeitos na tela e os pedidos por comando.

use crate::bandeja::{Bandeja, Estado, Pedido as DaBandeja};
use crate::config::Config;
use crate::controle::{Apoio, Controle, Evento as Aviso, Resposta, ANEL, APOIOS, EFEITOS, RASTRO, TINTA};
use crate::desenho::{opaca, ret, Fontes, Imagem, Lado, Ret, Tela};
use crate::janela::{Acao, Janela, Tecla, Visao};
use crate::palco::{self, Cena, Desenhado};
use crate::simulador::Simulador;
use crate::tinta::{ponta, Pedaco, Ponto, Riscos, Viva};
use crate::usb::{self, Porta};
use crate::instalar;
use so::{Id, Parte, ParteDoMonitor, Sistema};
use std::io;
use std::time::{Duration, Instant};

pub use so::{avisar_aberto, rodar};

/// O que muda de um sistema para o outro: janelas, mouse, teclado e foto da tela.
#[cfg_attr(unix, path = "app/linux.rs")]
#[cfg_attr(windows, path = "app/windows.rs")]
mod so;

pub const FUNCOES: [&str; 14] = [
    "proximo", "anterior", "iniciar", "sair", "preta", "tempo", "testar", "encerrar",
    "marcar", "quadro", "branca", "contagem", "borrao", "limpar",
];
/// Movimentos do ponteiro que soltam um efeito fixo.
const MOVEU: u32 = 10;
/// Um borrão menor que isto foi um clique sem querer.
const MENOR_BORRAO: f32 = 8.0;

#[derive(Clone, Copy, PartialEq)]
enum BotaoDoMouse {
    Esquerdo,
    Direito,
    Meio,
    Outro,
}

/// O desenho do ponteiro.
#[derive(Clone, Copy, PartialEq)]
enum Forma {
    Nenhuma,
    Seta,
    Mao,
    Cruz,
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

// Pedidos de quem chama o programa outra vez

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pedido {
    pub fundo: bool,
    pub simular: bool,
    pub fazer: Option<String>,
}

impl Pedido {
    /// None se houver algo desconhecido.
    pub fn ler<T: AsRef<str>>(args: &[T]) -> Option<Self> {
        let mut p = Pedido::default();
        let mut args = args.iter().map(|a| a.as_ref());
        while let Some(a) = args.next() {
            match a {
                "--fundo" => p.fundo = true,
                "--simular" => p.simular = true,
                "--fazer" => p.fazer = Some(args.next().filter(|f| FUNCOES.contains(f))?.into()),
                _ => return None,
            }
        }
        Some(p)
    }

    fn em_linha(&self) -> String {
        let mut l = String::new();
        if self.fundo {
            l += "--fundo ";
        }
        if self.simular {
            l += "--simular ";
        }
        if let Some(f) = &self.fazer {
            l += "--fazer ";
            l += f;
        }
        l + "\n"
    }
}

enum Papel {
    Janela,
    Efeito {
        monitor: Id,
        foto: Option<Imagem>,
        ponto: Option<Ponto>,
        /// Os cliques passam para o que está embaixo.
        passa: bool,
    },
    Aviso { titulo: String, texto: String, fim: Instant },
}

struct Superficie {
    id: Id,
    papel: Papel,
    parte: Parte,
    w: i32,
    h: i32,
    /// Escala da tela, em 120 avos.
    escala: u32,
    pronta: bool,
    suja: bool,
    mostrado: Option<Desenhado>,
}

struct Monitor {
    id: Id,
    /// Escala da tela, em 120 avos.
    escala: u32,
    parte: ParteDoMonitor,
    riscos: Riscos,
}

/// O que o ponteiro está riscando.
#[derive(Clone, Copy, PartialEq)]
enum Risco {
    /// Some sozinho; o número é o do efeito.
    Vivo(u8),
    Marca,
    Quadro,
    Borrao,
}

/// Um risco pela metade.
#[derive(Clone, Copy)]
struct Caneta {
    risco: Risco,
    monitor: Id,
    inicio: Ponto,
    ultimo: Ponto,
}

pub struct App {
    so: Sistema,
    monitores: Vec<Monitor>,
    superficies: Vec<Superficie>,
    fontes: Fontes,
    /// Superfície debaixo do mouse.
    mouse_em: Id,
    janela_com_foco: bool,
    shift: bool,

    janela: Janela,
    visao: Visao,
    config: Config,
    controle: Controle,
    simulador: Option<Simulador>,
    porta: Option<Porta>,
    erro_usb: bool,
    /// None se a sessão não tiver onde pôr o ícone: o aplicativo funciona igual.
    bandeja: Option<Bandeja>,

    cena: Option<Cena>,
    caneta: Option<Caneta>,
    /// O botão esquerdo está apertado sobre um efeito.
    apertado: bool,
    /// Quando saiu a última onda do anel.
    onda_em: Option<Instant>,
    /// Ajuda no pé da tela, por alguns segundos.
    dica: Option<(String, Instant)>,
    fim_da_pausa: Option<Instant>,
    pausa_tocou: bool,
    passos: u32,
    recado: Option<(String, Instant)>,
    foto_em: Option<Instant>,
    teste_ate: Option<Instant>,
    tecla_em: Option<(Tecla, Instant)>,
    salvar_em: Option<Instant>,
    passo_em: Instant,
    procurar_em: Instant,
    sair: bool,
}

impl App {
    fn com(so: Sistema, bandeja: Option<Bandeja>) -> Self {
        let agora = Instant::now();
        let mut app = App {
            so, monitores: vec![], superficies: vec![], fontes: Fontes::novas(), mouse_em: 0,
            janela_com_foco: false, shift: false, janela: Janela::default(),
            visao: Visao::default(), config: Config::carregar(), controle: Controle::default(),
            simulador: None, porta: None, erro_usb: false, bandeja, cena: None, caneta: None,
            apertado: false, onda_em: None, dica: None, fim_da_pausa: None, pausa_tocou: false,
            passos: 0, recado: None, foto_em: None, teste_ate: None, tecla_em: None,
            salvar_em: None, passo_em: agora, procurar_em: agora, sair: false,
        };
        app.ajustar_controle();
        app
    }

    /// Tudo o que se faz entre uma espera e outra.
    fn volta(&mut self) -> io::Result<()> {
        let agora = Instant::now();
        self.horarios(agora)?;
        self.avisos(agora)?;
        self.riscar(agora);
        self.animar(agora);
        self.aplicar(agora)?;
        self.atualizar_visao(agora);
        self.pintar()
    }

    /// Quanto dá para esperar até a próxima coisa com hora marcada, em milésimos.
    fn folga(&self) -> i32 {
        let proximo = [
            Some(self.passo_em), Some(self.procurar_em), self.foto_em, self.teste_ate,
            self.salvar_em, self.tecla_em.map(|t| t.1), self.recado.as_ref().map(|r| r.1),
            self.dica.as_ref().map(|d| d.1), self.proximo_segundo(Instant::now()),
        ];
        let fim_do_aviso = self.superficies.iter().filter_map(|s| match s.papel {
            Papel::Aviso { fim, .. } => Some(fim),
            _ => None,
        });
        let ate = proximo.into_iter().flatten().chain(fim_do_aviso).min().unwrap();
        ate.saturating_duration_since(Instant::now()).as_millis() as i32 + 1
    }

    fn salvar_se_mudou(&self) -> io::Result<()> {
        if self.salvar_em.is_some() { self.config.salvar() } else { Ok(()) }
    }

    fn ler_bandeja(&mut self) {
        let pedidos = match self.bandeja.as_mut().map(Bandeja::atender) {
            Some(Ok(p)) => p,
            Some(Err(_)) => {
                self.bandeja = None; // a barra ou o D-Bus fechou
                return;
            }
            None => return,
        };
        for p in pedidos {
            let fazer = match p {
                DaBandeja::Abrir => None,
                DaBandeja::Preta => Some("preta"),
                DaBandeja::Apoio(a) => Some(a.funcao()),
                DaBandeja::Limpar => Some("limpar"),
                DaBandeja::Tempo => Some("tempo"),
                DaBandeja::Encerrar => Some("encerrar"),
            };
            self.atender(Pedido { fazer: fazer.map(String::from), ..Pedido::default() });
        }
    }

    fn atender(&mut self, p: Pedido) {
        if p.simular && self.simulador.is_none() {
            self.alternar_simulacao();
        }
        match p.fazer.as_deref() {
            Some("proximo") => self.tecla(Tecla::Proximo),
            Some("anterior") => self.tecla(Tecla::Anterior),
            Some("iniciar") => self.tecla(Tecla::Iniciar),
            Some("sair") => self.tecla(Tecla::Sair),
            Some("preta") => self.controle.alternar_preta(),
            Some("tempo") => self.alternar_tempo(),
            Some("testar") => self.testar(),
            Some("limpar") => self.limpar(),
            Some(f) => match APOIOS.into_iter().find(|a| a.funcao() == f) {
                Some(a) => self.alternar_apoio(a),
                None => self.sair = true, // encerrar
            },
            None if !p.fundo => {
                // Uma janela nova recebe o foco; uma já aberta poderia ficar escondida.
                if !self.janela_com_foco && !self.trazer_janela() {
                    self.fechar_janela();
                    if let Err(e) = self.abrir_janela() {
                        eprintln!("h100: {e}");
                    }
                }
            }
            None => {}
        }
    }

    fn horarios(&mut self, agora: Instant) -> io::Result<()> {
        let venceu = |t: Option<Instant>| t.is_some_and(|t| agora >= t);
        if agora >= self.procurar_em {
            self.procurar_em = agora + ms(2000);
            self.procurar();
        }
        if agora >= self.passo_em {
            self.passo_em = agora + ms(250);
            if let Some(s) = &mut self.simulador {
                s.pulso();
            }
            let r = self.controle.passo(agora);
            self.responder(r);
        }
        if venceu(self.teste_ate) {
            self.teste_ate = None;
        }
        if venceu(self.dica.as_ref().map(|d| d.1)) {
            self.dica = None;
            self.sujar_efeitos();
        }
        if venceu(self.recado.as_ref().map(|r| r.1)) {
            self.recado = None;
        }
        if venceu(self.salvar_em) {
            self.salvar_em = None;
            if let Err(e) = self.config.salvar() {
                eprintln!("h100: não consegui guardar as preferências: {e}");
            }
        }
        if let Some((t, _)) = self.tecla_em.filter(|t| agora >= t.1) {
            self.tecla_em = None;
            self.enviar_tecla(t)?;
        }
        if venceu(self.foto_em) {
            // Antes da foto, a tela precisa ter saído com o que está no palco agora.
            let falta = |s: &Superficie| matches!(s.papel, Papel::Efeito { .. })
                && (!s.pronta || s.suja || s.parte.esperando());
            if self.superficies.iter().any(falta) {
                self.foto_em = Some(agora + ms(15));
            } else {
                self.foto_em = None;
                self.fotografar()?;
            }
        }
        let vencidos: Vec<_> = self.superficies.iter()
            .filter(|s| matches!(s.papel, Papel::Aviso { fim, .. } if agora >= fim))
            .map(|s| s.id).collect();
        for id in vencidos {
            self.destruir(id)?;
        }
        Ok(())
    }

    // Aparelho

    fn procurar(&mut self) {
        if self.porta.is_some() {
            return;
        }
        let achado = usb::achar();
        self.controle.receptor_presente(achado.is_some());
        self.erro_usb = false;
        if let Some((caminho, formato)) = achado {
            match Porta::abrir(&caminho, formato) {
                Ok(p) => self.porta = Some(p),
                Err(_) => self.erro_usb = true,
            }
        }
    }

    fn ler_aparelho(&mut self) {
        while let Some(p) = &mut self.porta {
            match p.ler() {
                Ok(Some(dados)) => {
                    let r = self.controle.receber(&dados, Instant::now());
                    self.responder(r);
                }
                Ok(None) => return,
                Err(_) => self.soltar_porta(),
            }
        }
    }

    fn responder(&mut self, r: Option<Resposta>) {
        if let (Some(r), Some(p)) = (r, &mut self.porta) {
            if let Err(e) = p.escrever(&r) {
                eprintln!("h100: o receptor não aceitou a resposta: {e}");
            }
        }
    }

    fn soltar_porta(&mut self) {
        self.porta = None;
        self.simulador = None;
        self.controle.receptor_presente(false);
    }

    fn alternar_simulacao(&mut self) {
        let ligar = self.simulador.is_none();
        self.soltar_porta();
        self.procurar_em = Instant::now();
        if ligar {
            match Simulador::novo() {
                Ok((s, p)) => {
                    self.simulador = Some(s);
                    self.porta = Some(p);
                    self.controle.receptor_presente(true);
                }
                Err(e) => self.recado(&format!("Não consegui simular: {e}")),
            }
        }
    }

    fn ajustar_controle(&mut self) {
        let (c, p) = (&mut self.controle, &self.config);
        (c.efeito, c.marcados, c.tamanho) = (p.efeito, p.efeitos, p.tamanho);
        c.apoio = c.apoio.filter(|a| p.apoios & a.bit() != 0);
        (c.velocidade, c.antiperda) = (p.velocidade, p.antiperda);
    }

    fn mudar(&mut self, f: impl FnOnce(&mut Config)) {
        let antes = self.config.clone();
        f(&mut self.config);
        if self.config != antes {
            self.ajustar_controle();
            self.salvar_em = Some(Instant::now() + ms(500));
        }
    }

    fn avisos(&mut self, agora: Instant) -> io::Result<()> {
        for a in std::mem::take(&mut self.controle.eventos) {
            match a {
                Aviso::Ajuste => {
                    let (e, t) = (self.controle.efeito, self.controle.tamanho);
                    self.mudar(|c| (c.efeito, c.tamanho) = (e, t));
                }
                Aviso::Bateria if self.controle.bateria_fraca => {
                    self.avisar("Bateria fraca", "Carregue o passador H100.", agora)?;
                }
                Aviso::Bateria => {}
                Aviso::Fim => {
                    self.avisar("Tempo esgotado", "O tempo da apresentação acabou.", agora)?;
                }
                Aviso::Perda => {
                    bipar();
                    self.avisar("Não esqueça o receptor USB", "O passador está desligado.", agora)?;
                }
            }
        }
        Ok(())
    }

    fn alternar_tempo(&mut self) {
        if self.controle.alarme_ligado() {
            self.controle.parar_alarme();
        } else {
            self.controle.iniciar_alarme(self.config.minutos, Instant::now());
        }
    }

    fn testar(&mut self) {
        if self.config.escolhido().is_none() {
            return self.recado("Marque ao menos um efeito do ponteiro na aba Efeitos");
        }
        self.teste_ate = Some(Instant::now() + ms(5000));
        self.onda_em = Some(Instant::now());
    }

    fn alternar_apoio(&mut self, a: Apoio) {
        if self.config.apoios & a.bit() == 0 {
            let texto = "Marque na aba Efeitos para usar.";
            if let Err(e) = self.avisar(&format!("{}: desativado", a.nome()), texto, Instant::now()) {
                eprintln!("h100: {e}");
            }
            return;
        }
        if !self.mostra_efeitos() {
            return self.recado("Este ambiente gráfico não permite mostrar os efeitos");
        }
        self.controle.alternar_apoio(a);
        self.dica = None;
        if self.controle.apoio == Some(a) {
            let dica = match a {
                Apoio::Marcar | Apoio::Quadro => "Segure e risque  ·  botão do meio limpa  ·  botão direito sai",
                Apoio::Borrao => "Arraste sobre o que quer esconder  ·  botão direito sai",
                Apoio::Contagem => "Clique para sair",
                Apoio::Branca => return,
            };
            self.dica = Some((dica.into(), Instant::now() + ms(5000)));
        }
    }

    fn limpar(&mut self) {
        let quadro = self.controle.apoio == Some(Apoio::Quadro);
        for m in &mut self.monitores {
            m.riscos.limpar(quadro);
        }
        self.caneta = None;
        // Uma foto já tirada ainda mostraria os riscos.
        if self.cena.as_ref().is_some_and(|c| c.foto().is_some()) {
            self.cena = None;
        }
        self.sujar_efeitos();
    }

    fn recado(&mut self, texto: &str) {
        eprintln!("h100: {texto}");
        self.recado = Some((texto.into(), Instant::now() + ms(4000)));
    }

    // Janela

    fn atualizar_visao(&mut self, agora: Instant) {
        let c = &self.controle;
        let simulando = self.simulador.is_some();
        let (situacao, detalhe) = if simulando {
            let m = self.simulador.as_ref().and_then(|s| s.visor).map_or(0, |v| v.minutos);
            let visor = if m > 0 { m.to_string() } else { "nada".into() };
            ("Simulando um H100", format!("No visor: {visor}"))
        } else if c.online {
            ("Passador conectado", match c.escolhido() {
                Some(e) => format!("Efeito atual: {}", EFEITOS[e as usize].to_lowercase()),
                None => "Nenhum efeito do ponteiro marcado".into(),
            })
        } else if self.erro_usb {
            (instalar::RECEPTOR_FECHADO, instalar::ajuda_do_receptor().into())
        } else if c.receptor {
            ("Passador desligado", "Ligue a chave na lateral do aparelho".into())
        } else {
            ("Receptor não encontrado", "Encaixe o receptor H100 na porta USB".into())
        };
        let faltas = self.faltas();
        let marcados = APOIOS.into_iter().filter(|a| self.config.apoios & a.bit() != 0);
        let riscado = self.monitores.iter().any(|m| m.riscos.ficam() || !m.riscos.quadro.vazia());
        let estado = Estado {
            situacao: situacao.into(),
            ligado: c.online,
            bateria_fraca: c.bateria_fraca,
            preta: c.preta,
            apoios: marcados.map(|a| (a, c.apoio == Some(a))).collect(),
            riscado,
            faltam: c.alarme_ligado().then(|| c.minutos_restantes(agora)),
            minutos: self.config.minutos,
        };
        if self.bandeja.as_mut().is_some_and(|b| b.mostrar(estado).is_err()) {
            self.bandeja = None;
        }
        let v = Visao {
            config: self.config.clone(),
            situacao: situacao.into(),
            detalhe: if c.bateria_fraca { "Bateria fraca: carregue o passador".into() } else { detalhe },
            problema: match faltas.is_empty() {
                true => String::new(),
                false => format!("Este ambiente gráfico não permite {}", faltas.join(" nem ")),
            },
            recado: self.recado.as_ref().map_or(String::new(), |r| r.0.clone()),
            ligado: c.online,
            simulando,
            pode_simular: simulando || !c.receptor,
            preta: c.preta,
            apoio: c.apoio,
            riscado,
            testando: self.teste_ate.is_some(),
            alarme: c.alarme_ligado(),
            segundos: c.segundos_restantes(agora),
            // Só olha o disco quando a janela está aberta.
            autostart: self.janela_aberta().is_some() && instalar::autostart_ligado(),
        };
        if v != self.visao {
            self.visao = v;
            self.sujar_janela();
        }
    }

    fn janela_aberta(&mut self) -> Option<&mut Superficie> {
        self.superficies.iter_mut().find(|s| matches!(s.papel, Papel::Janela))
    }

    fn sujar_janela(&mut self) {
        if let Some(s) = self.janela_aberta() {
            s.suja = true;
        }
    }

    fn fechar_janela(&mut self) {
        if let Some(id) = self.janela_aberta().map(|s| s.id) {
            let _ = self.destruir(id);
            self.janela_com_foco = false;
            self.janela.mover(None);
        }
    }

    fn agir(&mut self, a: Acao, valor: f32) {
        match a {
            Acao::Aba(i) => self.janela.trocar_aba(i),
            Acao::Fechar => self.fechar_janela(),
            Acao::Tecla(t) => self.tecla(t),
            Acao::Preta => self.controle.alternar_preta(),
            Acao::Testar => self.testar(),
            Acao::Apoio(a) => self.alternar_apoio(a),
            Acao::Limpar => self.limpar(),
            Acao::Marcar(e) => self.mudar(|c| c.marcar(e)),
            Acao::MarcarApoio(a) => self.mudar(|c| c.apoios ^= a.bit()),
            Acao::Contorno => self.mudar(|c| c.contorno = !c.contorno),
            Acao::Tempo => self.alternar_tempo(),
            Acao::Somar(m, n) => self.mudar(|c| m.mudar(c, m.ler(c) + n)),
            Acao::Barra(m) => self.mudar(|c| m.mudar(c, valor)),
            Acao::Simular => self.alternar_simulacao(),
            Acao::Aparelho(b) => {
                if let Some(s) = &mut self.simulador {
                    s.apertar(b);
                }
            }
            Acao::Efeito(e) => self.mudar(|c| c.efeito = e),
            Acao::Cor(cor) => self.mudar(|c| c.cor = cor),
            Acao::Cursor => self.mudar(|c| c.cursor = !c.cursor),
            Acao::Antiperda => self.mudar(|c| c.antiperda = !c.antiperda),
            Acao::Autostart => {
                if let Err(e) = instalar::mudar_autostart(!instalar::autostart_ligado()) {
                    self.recado(&format!("Não consegui mudar: {e}"));
                }
            }
            Acao::Encerrar => self.sair = true,
        }
        self.sujar_janela();
    }

    // Efeitos na tela

    /// O efeito do ponteiro que deve aparecer agora.
    fn efeito_aberto(&self) -> Option<u8> {
        let c = &self.controle;
        let aberto = (c.aberto || self.teste_ate.is_some()) && !c.preta && c.apoio.is_none();
        c.escolhido().filter(|_| aberto)
    }

    fn aplicar(&mut self, agora: Instant) -> io::Result<()> {
        let c = &self.controle;
        let mut nova = Cena {
            efeito: self.efeito_aberto(),
            apoio: c.apoio,
            preta: c.preta,
            fixo: c.fixo,
            fica: self.monitores.iter().any(|m| m.riscos.ficam() || !m.riscos.vivas.is_empty()),
            na_foto: self.foto_em.is_some() || self.fotos_indo(),
            config: self.config.clone(),
        };
        if self.cena.as_ref() == Some(&nova) {
            return Ok(());
        }
        let antes = self.cena.take();
        if nova.efeito == Some(ANEL) && antes.as_ref().is_none_or(|a| a.efeito != Some(ANEL)) {
            self.onda_em = Some(agora);
        }
        let contando = |c: &Cena| c.apoio == Some(Apoio::Contagem);
        if !contando(&nova) {
            self.fim_da_pausa = None;
        } else if self.fim_da_pausa.is_none() {
            self.pausa_tocou = false;
            self.fim_da_pausa = Some(agora + Duration::from_secs(self.config.pausa as u64 * 60));
        }
        if !self.mostra_efeitos() || !(nova.fica || nova.segura_o_mouse()) {
            nova.na_foto = false;
            self.cena = Some(nova);
            self.largar_fotos()?;
            return self.fechar_efeitos();
        }
        let foto = nova.foto();
        if foto.is_none() {
            self.largar_fotos()?;
            nova.na_foto = false;
            for s in &mut self.superficies {
                if let Papel::Efeito { foto, .. } = &mut s.papel {
                    *foto = None;
                }
            }
        } else if foto != antes.as_ref().and_then(Cena::foto) {
            // A foto não pode incluir o efeito anterior: tira tudo e espera um instante. O que
            // fica na tela continua, senão a foto mostraria o que um borrão esconde.
            self.largar_fotos()?;
            self.foto_em = Some(agora + ms(if nova.fica { 30 } else { 60 }));
            nova.na_foto = true;
            if !nova.fica {
                self.fechar_efeitos()?;
            }
        }
        let espera_vazia = nova.na_foto && !nova.fica;
        self.cena = Some(nova);
        if !antes.is_some_and(|a| a.fixo) {
            self.passos = 0;
        }
        if espera_vazia {
            return self.fechar_efeitos();
        }
        self.abrir_efeitos()?;
        self.sujar_efeitos();
        self.mudar_cursor()
    }

    fn sujar_efeitos(&mut self) {
        for s in &mut self.superficies {
            s.suja |= matches!(s.papel, Papel::Efeito { .. });
        }
    }

    /// Abre os que faltam, um em cada monitor.
    fn abrir_efeitos(&mut self) -> io::Result<()> {
        let telas: Vec<_> = self.monitores.iter().map(|m| m.id).collect();
        for monitor in telas {
            if self.superficies.iter().any(|s| matches!(s.papel, Papel::Efeito { monitor: m, .. } if m == monitor)) {
                continue;
            }
            self.abrir_efeito(monitor, Papel::Efeito { monitor, foto: None, ponto: None, passa: false })?;
        }
        Ok(())
    }

    /// Onde está o ponteiro, se estiver sobre um efeito.
    fn sobre_efeito(&self) -> Option<(Id, Ponto)> {
        self.superficies.iter().find(|s| s.id == self.mouse_em).and_then(|s| match s.papel {
            Papel::Efeito { monitor, ponto, .. } => ponto.map(|p| (monitor, p)),
            _ => None,
        })
    }

    /// Continua, começa ou termina o risco do ponteiro.
    fn riscar(&mut self, agora: Instant) {
        if self.foto_em.is_some() || self.fotos_indo() {
            return;
        }
        let segurando = self.controle.aberto || self.apertado;
        let risco = match (self.controle.apoio, self.efeito_aberto()) {
            (Some(Apoio::Marcar), _) if segurando => Some(Risco::Marca),
            (Some(Apoio::Quadro), _) if segurando => Some(Risco::Quadro),
            (Some(Apoio::Borrao), _) if segurando => Some(Risco::Borrao),
            (_, Some(e @ (RASTRO | TINTA))) => Some(Risco::Vivo(e)),
            _ => None,
        };
        let Some(risco) = risco else {
            if let Some(c) = self.caneta.take().filter(|c| c.risco == Risco::Borrao) {
                self.esconder(c);
            }
            return;
        };
        let Some((monitor, p)) = self.sobre_efeito() else { return };
        let antes = self.caneta.filter(|c| c.risco == risco && c.monitor == monitor);
        if antes.is_some_and(|c| c.ultimo == p) {
            return;
        }
        let (a, inicio) = antes.map_or((p, p), |c| (c.ultimo, c.inicio));
        self.caneta = Some(Caneta { risco, monitor, inicio, ultimo: p });
        let (tamanho, cor) = (self.config.tamanho, self.config.cor);
        if let Some(m) = self.monitores.iter_mut().find(|m| m.id == monitor) {
            let pedaco = |quadro| {
                let (grossura, cor) = ponta(quadro, tamanho, cor);
                Pedaco { a, b: p, grossura, cor }
            };
            match risco {
                Risco::Vivo(efeito) => m.riscos.vivas.push(Viva { a, b: p, em: agora, efeito }),
                Risco::Marca => m.riscos.marca.riscar(pedaco(false)),
                Risco::Quadro => m.riscos.quadro.riscar(pedaco(true)),
                Risco::Borrao => {}
            }
        }
        self.sujar_efeitos();
    }

    /// Guarda o trecho escolhido para o borrão e sai do modo de escolher.
    fn esconder(&mut self, c: Caneta) {
        let r = trecho(&c);
        self.sujar_efeitos();
        if self.controle.apoio != Some(Apoio::Borrao) || r.w < MENOR_BORRAO || r.h < MENOR_BORRAO {
            return;
        }
        let foto = self.superficies.iter().find_map(|s| match &s.papel {
            Papel::Efeito { monitor, foto, .. } if *monitor == c.monitor => foto.clone(),
            _ => None,
        });
        if let Some(m) = self.monitores.iter_mut().find(|m| m.id == c.monitor) {
            m.riscos.borroes.push((r, foto));
        }
        self.controle.apoio = None;
        self.dica = None;
    }

    /// O que muda sozinho com o tempo. O compositor chama de volta a cada quadro mostrado.
    fn animar(&mut self, agora: Instant) {
        let mut mudou = false;
        for m in &mut self.monitores {
            mudou |= m.riscos.envelhecer(agora);
        }
        if let Some(o) = self.onda_em {
            mudou = true;
            if agora.saturating_duration_since(o) >= palco::ONDA {
                self.onda_em = None;
            }
        }
        if let Some(fim) = self.fim_da_pausa {
            let falta = segundos_ate(fim, agora);
            let mostrado = self.superficies.iter().find_map(|s| s.mostrado.as_ref()).map(|d| d.falta);
            mudou |= mostrado.is_some_and(|m| m != falta);
            if falta == 0 && !self.pausa_tocou {
                self.pausa_tocou = true;
                bipar();
            }
        }
        if mudou {
            self.sujar_efeitos();
        }
    }

    /// Quando o relógio da pausa muda.
    fn proximo_segundo(&self, agora: Instant) -> Option<Instant> {
        let fim = self.fim_da_pausa?;
        let falta = segundos_ate(fim, agora);
        (falta > 0).then(|| fim - Duration::from_secs(falta - 1))
    }

    fn fechar_efeitos(&mut self) -> io::Result<()> {
        let ids: Vec<_> = self.superficies.iter()
            .filter(|s| matches!(s.papel, Papel::Efeito { .. })).map(|s| s.id).collect();
        ids.into_iter().try_for_each(|id| self.destruir(id))
    }

    /// Mostra um cartão no canto da tela por alguns segundos.
    fn avisar(&mut self, titulo: &str, texto: &str, agora: Instant) -> io::Result<()> {
        eprintln!("h100: {titulo}. {texto}");
        if !self.mostra_efeitos() {
            self.recado = Some((titulo.into(), agora + ms(4000)));
            return Ok(());
        }
        let velho = self.superficies.iter().find(|s| matches!(s.papel, Papel::Aviso { .. }));
        if let Some(id) = velho.map(|s| s.id) {
            self.destruir(id)?;
        }
        self.abrir_aviso(Papel::Aviso { titulo: titulo.into(), texto: texto.into(), fim: agora + ms(7000) })
    }

    /// Abre os efeitos com as fotos que chegaram.
    fn mostrar_com(&mut self, mut fotos: Vec<(Id, Option<Imagem>)>) -> io::Result<()> {
        let Some(cena) = &mut self.cena else { return Ok(()) };
        cena.na_foto = false;
        let Some(tipo) = cena.foto() else { return Ok(()) };
        self.abrir_efeitos()?;
        for s in &mut self.superficies {
            if let Papel::Efeito { monitor, foto, .. } = &mut s.papel {
                let nova = fotos.iter_mut().find(|f| f.0 == *monitor).and_then(|f| f.1.take());
                *foto = nova.map(|i| tipo.preparar(i));
                // A imagem depende da foto, que não entra na comparação do que mudou.
                (s.suja, s.mostrado) = (true, None);
                s.parte.refazer();
            }
        }
        self.mudar_cursor()
    }

    // Teclas

    /// Manda a tecla para a apresentação. Um clique na janela deixa o foco nela, então ele
    /// volta antes para a janela anterior.
    fn tecla(&mut self, t: Tecla) {
        let mut espera = ms(0);
        if self.janela_com_foco {
            match self.devolver_foco() {
                Ok(Some(n)) => espera = n,
                Ok(None) => {}
                Err(e) => return self.recado(&format!("Não consegui voltar para a outra janela: {e}")),
            }
        }
        self.tecla_em = Some((t, Instant::now() + espera));
    }

    // Desenho

    fn pintar(&mut self) -> io::Result<()> {
        for i in 0..self.superficies.len() {
            let s = &self.superficies[i];
            if s.pronta && s.suja && !s.parte.esperando() && s.w > 0 && s.h > 0 {
                self.pintar_uma(i)?;
            }
        }
        Ok(())
    }

    /// Desenha a superfície `i` em `pontos`, que mostra `tem`. Devolve o pedaço que mudou, em
    /// pontos, e, se mudou quem recebe os cliques, se eles passam. None: nada a mostrar.
    fn compor(&mut self, i: usize, pontos: &mut [u32], (w, h): (usize, usize), tem: &mut Option<Desenhado>) -> Option<(Ret, Option<bool>)> {
        let s = &mut self.superficies[i];
        let escala = s.escala as f32 / 120.0;
        let mut t = Tela::nova(pontos, w, h, escala);
        let mut dano = None;
        let mut regiao = None;
        match &mut s.papel {
            Papel::Janela => self.janela.desenhar(&mut t, &mut self.fontes, &self.visao),
            Papel::Aviso { titulo, texto, .. } => {
                let r = ret(0.0, 0.0, s.w as f32, s.h as f32);
                t.limpar(0);
                t.caixa(r, 14.0, opaca(0x26262B));
                t.texto(&mut self.fontes.forte, titulo, 18.0, 32.0, 16.0, opaca(0xFFFFFF), Lado::Esquerda);
                t.texto(&mut self.fontes.normal, texto, 18.0, 55.0, 14.0, opaca(0xD8D8DE), Lado::Esquerda);
            }
            Papel::Efeito { monitor, foto, ponto, passa } => {
                let cena = self.cena.as_ref()?;
                let m = self.monitores.iter_mut().find(|m| m.id == *monitor)?;
                let agora = Instant::now();
                let escolhendo = self.caneta.filter(|c| c.risco == Risco::Borrao && c.monitor == *monitor);
                let falta = self.fim_da_pausa.map_or(0, |f| segundos_ate(f, agora));
                let dica = self.dica.as_ref().map(|d| d.0.clone()).filter(|_| cena.apoio.is_some());
                let d = Desenhado::novo(cena.clone(), *ponto, escolhendo.as_ref().map(trecho), falta, dica, &m.riscos);
                dano = d.diferenca(&s.mostrado, &m.riscos);
                // Mandar de novo uma imagem igual faria a foto esperar à toa até um segundo.
                let igual = dano.is_some_and(|r| r.w <= 0.0 || r.h <= 0.0);
                if igual && *passa != cena.segura_o_mouse() {
                    s.suja = false;
                    return None;
                }
                if let Some(r) = d.diferenca(tem, &m.riscos) {
                    t.cortar(r);
                }
                palco::pintar(&mut t, &mut self.fontes, &d, &mut m.riscos, foto.as_ref(), self.onda_em, agora);
                if *passa == cena.segura_o_mouse() {
                    *passa = !*passa;
                    regiao = Some(*passa);
                }
                *tem = Some(d.clone());
                s.mostrado = Some(d);
            }
        }
        s.suja = false;
        // Uma folga em volta cobre os arredondamentos.
        let toda = ret(0.0, 0.0, w as f32, h as f32);
        let dano = dano.map_or(toda, |r| {
            ret(r.x * escala, r.y * escala, r.w * escala, r.h * escala).menor(-2.0).corte(&toda)
        });
        Some((dano, regiao))
    }

    // Mouse e teclado

    fn mudar_cursor(&mut self) -> io::Result<()> {
        let id = self.mouse_em;
        let Some(s) = self.superficies.iter().find(|s| s.id == id) else { return Ok(()) };
        let forma = match (&s.papel, &self.cena) {
            (Papel::Janela, _) if self.janela.sobre_botao(&self.visao) => Forma::Mao,
            (Papel::Efeito { .. }, Some(c)) => match c.apoio {
                Some(Apoio::Borrao) => Forma::Cruz,
                None if !c.preta && c.config.cursor => Forma::Seta,
                _ => Forma::Nenhuma, // o próprio efeito mostra o lugar
            },
            _ => Forma::Seta,
        };
        self.por_cursor(forma)
    }

    fn mouse_entrou(&mut self, id: Id, x: f32, y: f32) -> io::Result<()> {
        self.mouse_em = id;
        self.andou(x, y);
        self.mudar_cursor()
    }

    fn mouse_andou(&mut self, x: f32, y: f32) -> io::Result<()> {
        let antes = self.janela.sobre_botao(&self.visao);
        self.andou(x, y);
        match antes != self.janela.sobre_botao(&self.visao) {
            true => self.mudar_cursor(),
            false => Ok(()),
        }
    }

    fn mouse_saiu(&mut self, id: Id) {
        self.mouse_em = 0;
        (self.caneta, self.apertado) = (None, false);
        self.janela.mover(None);
        self.sujar_janela();
        if let Some(s) = self.superficies.iter_mut().find(|s| s.id == id) {
            if let Papel::Efeito { ponto, .. } = &mut s.papel {
                *ponto = None;
                s.suja = true;
            }
        }
    }

    fn rolou(&mut self, quanto: f32) {
        if self.mouse_na_janela() {
            self.janela.rolar(quanto);
            self.sujar_janela();
        }
    }

    /// Uma tecla do teclado, pelo código do Linux, com a nossa janela em foco.
    fn teclou(&mut self, codigo: u32) {
        if let Some(a) = self.janela.tecla(codigo, self.shift, &self.visao) {
            self.agir(a, 0.0);
        }
        self.sujar_janela();
    }

    fn mouse_na_janela(&mut self) -> bool {
        let id = self.mouse_em;
        self.janela_aberta().is_some_and(|s| s.id == id)
    }

    fn andou(&mut self, x: f32, y: f32) {
        if self.mouse_na_janela() {
            if let Some((a, v)) = self.janela.mover(Some((x, y))) {
                self.agir(a, v);
            }
            return self.sujar_janela();
        }
        let id = self.mouse_em;
        let Some(s) = self.superficies.iter_mut().find(|s| s.id == id) else { return };
        let Papel::Efeito { ponto, .. } = &mut s.papel else { return };
        if *ponto == Some((x, y)) {
            return;
        }
        s.suja = true;
        let andou = ponto.replace((x, y)).is_some();
        self.riscar(Instant::now());
        if andou && self.controle.fixo {
            self.passos += 1;
            if self.passos > MOVEU {
                self.passos = 0;
                let r = self.controle.soltar_fixo(Instant::now());
                self.responder(r);
            }
        }
    }

    /// Verdadeiro: apertou um lugar vazio do topo, que move a janela.
    fn clique(&mut self, botao: BotaoDoMouse, apertou: bool) -> bool {
        if !self.mouse_na_janela() {
            if self.mouse_em != 0 {
                self.clique_no_efeito(botao, apertou);
            }
            return false;
        }
        if botao != BotaoDoMouse::Esquerdo {
            return false;
        }
        let mut arrastar = false;
        if apertou {
            let (em_algo, acao) = self.janela.apertar(&self.visao);
            if let Some((a, v)) = acao {
                self.agir(a, v);
            }
            arrastar = !em_algo;
        } else if let Some(a) = self.janela.soltar(&self.visao) {
            self.agir(a, 0.0);
        }
        self.sujar_janela();
        arrastar
    }

    fn clique_no_efeito(&mut self, botao: BotaoDoMouse, apertou: bool) {
        // O risco vai até o último lugar do ponteiro antes de o botão mudar.
        self.riscar(Instant::now());
        if !apertou {
            self.apertado &= botao != BotaoDoMouse::Esquerdo;
        } else if self.controle.preta {
            self.controle.preta = false;
        } else {
            match self.controle.apoio {
                Some(a) if !a.desenha() || botao == BotaoDoMouse::Direito => self.controle.apoio = None,
                Some(Apoio::Marcar | Apoio::Quadro) if botao == BotaoDoMouse::Meio => self.limpar(),
                Some(_) => self.apertado |= botao == BotaoDoMouse::Esquerdo,
                None => self.onda_em = Some(Instant::now()),
            }
        }
        self.riscar(Instant::now());
    }
}

/// O retângulo entre onde o arrasto começou e onde está.
fn trecho(c: &Caneta) -> Ret {
    let ((ax, ay), (bx, by)) = (c.inicio, c.ultimo);
    ret(ax.min(bx), ay.min(by), (ax - bx).abs(), (ay - by).abs())
}

/// Arredonda para cima, para a contagem começar no valor cheio.
fn segundos_ate(fim: Instant, agora: Instant) -> u64 {
    fim.saturating_duration_since(agora).as_millis().div_ceil(1000) as u64
}

/// Toca dois bipes. O som é gerado aqui.
fn bipar() {
    const TAXA: u32 = 22050;
    let onda: Vec<u8> = (0..TAXA * 6 / 10)
        .map(|i| match i % 6600 < 3300 {
            true => (9000.0 * (i as f32 * 880.0 * std::f32::consts::TAU / TAXA as f32).sin()) as i16,
            false => 0,
        })
        .flat_map(i16::to_le_bytes)
        .collect();
    let n = onda.len() as u32;
    let mut wav = Vec::new();
    wav.extend(b"RIFF");
    wav.extend((36 + n).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    for v in [16, 1 | 1 << 16, TAXA, TAXA * 2, 2 | 16 << 16] {
        wav.extend(v.to_le_bytes());
    }
    wav.extend(b"data");
    wav.extend(n.to_le_bytes());
    wav.extend(onda);
    so::tocar(wav);
}
