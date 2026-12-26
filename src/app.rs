//! O serviço: junta o aparelho, a janela, os efeitos na tela e os pedidos por comando.

use crate::bandeja::{Bandeja, Estado, Pedido as DaBandeja};
use crate::config::Config;
use crate::controle::{Apoio, Controle, Evento as Aviso, Resposta, ANEL, APOIOS, EFEITOS, RASTRO, TINTA};
use crate::desenho::{opaca, ret, Fontes, Imagem, Lado, Ret, Tela};
use crate::janela::{Acao, Janela, Tecla, Visao};
use crate::palco::{self, Cena, Desenhado};
use crate::simulador::Simulador;
use crate::sistema::{self, Memoria};
use crate::tinta::{ponta, Pedaco, Ponto, Riscos, Viva};
use crate::usb::{self, Porta};
use crate::wayland::{Arg, Conexao, Evento, Id, Tipo, DISPLAY};
use crate::{instalar, APP_ID};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use std::{env, fs};

use Arg::{F, I, S, U};

pub const FUNCOES: [&str; 14] = [
    "proximo", "anterior", "iniciar", "sair", "preta", "tempo", "testar", "encerrar",
    "marcar", "quadro", "branca", "contagem", "borrao", "limpar",
];
/// Movimentos do ponteiro que soltam um efeito fixo.
const MOVEU: u32 = 10;
const BOTAO_ESQUERDO: u32 = 272;
const BOTAO_DIREITO: u32 = 273;
const BOTAO_DO_MEIO: u32 = 274;
/// Um borrão menor que isto foi um clique sem querer.
const MENOR_BORRAO: f32 = 8.0;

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

fn caminho_do_soquete() -> PathBuf {
    let tela = env::var("WAYLAND_DISPLAY").unwrap_or("wayland-0".into()).replace('/', "_");
    let pasta = env::var_os("XDG_RUNTIME_DIR").unwrap_or("/tmp".into());
    PathBuf::from(pasta).join(format!("h100-apresentador-{tela}.sock"))
}

/// Passa o pedido para o programa já aberto. Falso se não houver um.
pub fn avisar_aberto(p: &Pedido) -> bool {
    let Ok(mut s) = UnixStream::connect(caminho_do_soquete()) else { return false };
    let _ = s.set_read_timeout(Some(ms(2000)));
    let mut resposta = String::new();
    s.write_all(p.em_linha().as_bytes()).is_ok() && {
        let _ = s.read_to_string(&mut resposta);
        true
    }
}

pub fn rodar(p: Pedido) -> io::Result<()> {
    if avisar_aberto(&p) || p.fazer.as_deref() == Some("encerrar") {
        return Ok(());
    }
    let caminho = caminho_do_soquete();
    let _ = fs::remove_file(&caminho); // sobrou de um programa que não existe mais
    let ouvido = UnixListener::bind(&caminho)?;
    ouvido.set_nonblocking(true)?;
    let mut app = App::novo(ouvido)?;
    app.atender(p);
    let fim = app.laco();
    let _ = fs::remove_file(caminho);
    if app.salvar_em.is_some() {
        app.config.salvar()?;
    }
    fim
}

// Superfícies

/// Uma imagem que o compositor pode estar usando.
struct Quadro {
    id: Id,
    memoria: Memoria,
    w: usize,
    h: usize,
    livre: bool,
    /// O que está desenhado nela.
    tem: Option<Desenhado>,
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
    /// Objetos ligados a ela, na ordem de destruir, com o código do pedido de destruição.
    partes: Vec<(Id, u16)>,
    janelinha: Option<Id>,
    w: i32,
    h: i32,
    /// Escala da tela, em 120 avos.
    escala: u32,
    quadros: Vec<Quadro>,
    pronta: bool,
    suja: bool,
    /// O compositor avisa por aqui quando vale desenhar de novo.
    espera: Option<Id>,
    mostrado: Option<Desenhado>,
}

#[derive(Default)]
struct Globais {
    compositor: Id,
    shm: Id,
    assento: Id,
    wm: Id,
    camadas: Id,
    copiador: Id,
    teclados: Id,
    janelinhas: Id,
    escalas: Id,
    cursores: Id,
}

struct Monitor {
    id: Id,
    nome: u32,
    escala: i32,
    /// Giro da tela, de 0 a 7, como no Wayland.
    giro: u32,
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

/// Uma foto da tela a caminho.
struct Copia {
    id: Id,
    monitor: Id,
    buffer: Id,
    memoria: Option<Memoria>,
    formato: u32,
    w: usize,
    h: usize,
    passo: usize,
    invertida: bool,
    pronta: Option<Option<Imagem>>,
}

pub struct App {
    wl: Conexao,
    g: Globais,
    versao_copia: u32,
    monitores: Vec<Monitor>,
    superficies: Vec<Superficie>,
    fontes: Fontes,
    ponteiro: Id,
    cursor: Id,
    teclado: Id,
    /// Superfície debaixo do mouse e o número do último evento de entrada.
    mouse_em: Id,
    entrada: u32,
    janela_com_foco: bool,
    shift: bool,

    janela: Janela,
    visao: Visao,
    config: Config,
    controle: Controle,
    simulador: Option<Simulador>,
    porta: Option<Porta>,
    erro_usb: bool,
    ouvido: UnixListener,
    /// None sem D-Bus na sessão: o aplicativo funciona igual, só que sem ícone.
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
    copias: Vec<Copia>,
    /// Teclados virtuais à espera de o compositor ler a tecla.
    teclas_indo: Vec<(Id, Id)>,
    recado: Option<(String, Instant)>,
    foto_em: Option<Instant>,
    teste_ate: Option<Instant>,
    tecla_em: Option<(Tecla, Instant)>,
    salvar_em: Option<Instant>,
    passo_em: Instant,
    procurar_em: Instant,
    inicio: Instant,
    sair: bool,
}

impl App {
    fn novo(ouvido: UnixListener) -> io::Result<Self> {
        let wl = Conexao::abrir().map_err(|e| {
            io::Error::new(e.kind(), format!("não achei uma sessão Wayland aberta ({e})"))
        })?;
        let config = Config::carregar();
        let agora = Instant::now();
        let mut app = App {
            wl, g: Globais::default(), versao_copia: 1, monitores: vec![], superficies: vec![],
            fontes: Fontes::novas(), ponteiro: 0, cursor: 0, teclado: 0, mouse_em: 0, entrada: 0,
            janela_com_foco: false, shift: false, janela: Janela::default(),
            visao: Visao::default(), config, controle: Controle::default(), simulador: None,
            porta: None, erro_usb: false, ouvido, bandeja: Bandeja::abrir().ok(), cena: None,
            caneta: None, apertado: false, onda_em: None, dica: None, fim_da_pausa: None, pausa_tocou: false, passos: 0, copias: vec![],
            teclas_indo: vec![], recado: None, foto_em: None, teste_ate: None, tecla_em: None,
            salvar_em: None, passo_em: agora, procurar_em: agora, inicio: agora, sair: false,
        };
        app.ajustar_controle();
        let registro = app.wl.novo(Tipo::Registro);
        app.wl.pedir(DISPLAY, 1, &[U(registro)])?;
        app.ida_e_volta()?;
        if app.g.compositor == 0 || app.g.shm == 0 || app.g.wm == 0 {
            return Err(io::Error::other("este ambiente gráfico não tem o básico do Wayland"));
        }
        app.ida_e_volta()?; // detalhes dos monitores, do mouse e do teclado
        Ok(app)
    }

    /// Espera o compositor terminar o que já foi pedido.
    fn ida_e_volta(&mut self) -> io::Result<()> {
        let id = self.wl.novo(Tipo::Resposta);
        self.wl.pedir(DISPLAY, 0, &[U(id)])?;
        self.wl.enviar()?;
        loop {
            while let Some(e) = self.wl.proximo_evento()? {
                if e.de == id {
                    return Ok(());
                }
                self.evento(e)?;
            }
            sistema::esperar(&[self.wl.fd()], 5000)?;
            self.wl.receber()?;
        }
    }

    fn laco(&mut self) -> io::Result<()> {
        while !self.sair {
            let agora = Instant::now();
            self.horarios(agora)?;
            self.avisos(agora)?;
            self.riscar(agora);
            self.animar(agora);
            self.aplicar(agora)?;
            self.atualizar_visao(agora);
            self.pintar()?;
            self.wl.enviar()?;

            let proximo = [
                Some(self.passo_em), Some(self.procurar_em), self.foto_em, self.teste_ate,
                self.salvar_em, self.tecla_em.map(|t| t.1), self.recado.as_ref().map(|r| r.1),
                self.dica.as_ref().map(|d| d.1), self.proximo_segundo(agora),
            ];
            let fim_do_aviso = self.superficies.iter().filter_map(|s| match s.papel {
                Papel::Aviso { fim, .. } => Some(fim),
                _ => None,
            });
            let ate = proximo.into_iter().flatten().chain(fim_do_aviso).min().unwrap();
            let falta = ate.saturating_duration_since(Instant::now()).as_millis() as i32 + 1;
            // O sistema pula os que valem -1.
            let fds = [
                self.wl.fd(), self.ouvido.as_raw_fd(), self.porta.as_ref().map_or(-1, |p| p.fd()),
                self.bandeja.as_ref().map_or(-1, |b| b.fd()),
            ];
            let prontos = sistema::esperar(&fds, falta)?;
            if prontos[2] {
                self.ler_aparelho();
            }
            if prontos[1] {
                self.ouvir();
            }
            if prontos[3] {
                self.ler_bandeja();
            }
            if prontos[0] {
                self.wl.receber()?;
                while let Some(e) = self.wl.proximo_evento()? {
                    self.evento(e)?;
                }
            }
        }
        Ok(())
    }

    fn ouvir(&mut self) {
        while let Ok((s, _)) = self.ouvido.accept() {
            let _ = s.set_nonblocking(false);
            let _ = s.set_read_timeout(Some(ms(300)));
            let mut linha = String::new();
            if BufReader::new((&s).take(200)).read_line(&mut linha).is_err() {
                continue;
            }
            let args: Vec<_> = linha.split_whitespace().collect();
            if let Some(p) = Pedido::ler(&args) {
                self.atender(p);
                let _ = (&s).write_all(b"ok\n");
            }
        }
    }

    fn ler_bandeja(&mut self) {
        let pedidos = match self.bandeja.as_mut().map(Bandeja::atender) {
            Some(Ok(p)) => p,
            Some(Err(_)) => {
                self.bandeja = None; // o D-Bus fechou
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
                if !self.janela_com_foco {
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
                && (!s.pronta || s.suja || s.espera.is_some());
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
        let achado = usb::procurar(Path::new("/sys/class/hidraw"));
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
        if self.g.camadas == 0 {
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
            ("Sem permissão para usar o receptor", match instalar::appimage() {
                Some(_) => "No terminal, rode este AppImage com --liberar e reconecte o receptor",
                None => "Rode h100-apresentador --instalar e reconecte o receptor",
            }.into())
        } else if c.receptor {
            ("Passador desligado", "Ligue a chave na lateral do aparelho".into())
        } else {
            ("Receptor não encontrado", "Encaixe o receptor H100 na porta USB".into())
        };
        let mut faltas = vec![];
        if self.g.camadas == 0 {
            faltas.push("mostrar os efeitos");
        }
        if self.g.teclados == 0 {
            faltas.push("enviar teclas");
        }
        if self.g.camadas != 0 && self.g.copiador == 0 {
            faltas.push("usar a lupa e o desfoque");
        }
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
            autostart: self.janela_aberta().is_some() && instalar::autostart().exists(),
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

    fn abrir_janela(&mut self) -> io::Result<()> {
        let s = self.superficie(Papel::Janela, 120)?;
        let xdg = self.wl.novo(Tipo::XdgSuperficie);
        self.wl.pedir(self.g.wm, 2, &[U(xdg), U(s)])?;
        let top = self.wl.novo(Tipo::Toplevel);
        self.wl.pedir(xdg, 1, &[U(top)])?;
        self.wl.pedir(top, 2, &[S("Apresentador H100")])?;
        self.wl.pedir(top, 3, &[S(APP_ID)])?;
        self.wl.pedir(top, 8, &[I(420), I(420)])?;
        self.wl.pedir(s, 6, &[])?;
        let sup = self.superficies.last_mut().unwrap();
        sup.partes.splice(0..0, [(top, 0), (xdg, 0)]);
        (sup.w, sup.h) = (592, 800);
        Ok(())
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
                if let Err(e) = instalar::mudar_autostart(!instalar::autostart().exists()) {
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
            na_foto: self.foto_em.is_some() || !self.copias.is_empty(),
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
        if self.g.camadas == 0 || !(nova.fica || nova.segura_o_mouse()) {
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
        let telas: Vec<_> = self.monitores.iter().map(|m| (m.id, m.escala)).collect();
        for (monitor, escala) in telas {
            if self.superficies.iter().any(|s| matches!(s.papel, Papel::Efeito { monitor: m, .. } if m == monitor)) {
                continue;
            }
            let papel = Papel::Efeito { monitor, foto: None, ponto: None, passa: false };
            let s = self.superficie(papel, escala as u32 * 120)?;
            // Ancorada nos quatro lados, por cima de tudo.
            self.camada(s, monitor, "h100-efeitos", 15, (0, 0))?;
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
        if self.foto_em.is_some() || !self.copias.is_empty() {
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

    fn camada(&mut self, s: Id, monitor: Id, nome: &str, ancora: u32, (w, h): (u32, u32)) -> io::Result<()> {
        let c = self.wl.novo(Tipo::Camada);
        self.wl.pedir(self.g.camadas, 0, &[U(c), U(s), U(monitor), U(3), S(nome)])?;
        self.wl.pedir(c, 0, &[U(w), U(h)])?;
        self.wl.pedir(c, 1, &[U(ancora)])?;
        self.wl.pedir(c, 2, &[I(-1)])?;
        if w > 0 {
            self.wl.pedir(c, 3, &[I(16), I(16), I(16), I(16)])?;
        }
        self.wl.pedir(s, 6, &[])?;
        self.superficies.last_mut().unwrap().partes.insert(0, (c, 7));
        Ok(())
    }

    fn fechar_efeitos(&mut self) -> io::Result<()> {
        let ids: Vec<_> = self.superficies.iter()
            .filter(|s| matches!(s.papel, Papel::Efeito { .. })).map(|s| s.id).collect();
        ids.into_iter().try_for_each(|id| self.destruir(id))
    }

    /// Mostra um cartão no canto da tela por alguns segundos.
    fn avisar(&mut self, titulo: &str, texto: &str, agora: Instant) -> io::Result<()> {
        eprintln!("h100: {titulo}. {texto}");
        if self.g.camadas == 0 {
            self.recado = Some((titulo.into(), agora + ms(4000)));
            return Ok(());
        }
        let velho = self.superficies.iter().find(|s| matches!(s.papel, Papel::Aviso { .. }));
        if let Some(id) = velho.map(|s| s.id) {
            self.destruir(id)?;
        }
        let papel = Papel::Aviso { titulo: titulo.into(), texto: texto.into(), fim: agora + ms(7000) };
        let escala = self.monitores.first().map_or(1, |m| m.escala) as u32 * 120;
        let s = self.superficie(papel, escala)?;
        self.deixar_passar(s, true)?;
        self.camada(s, 0, "h100-aviso", 1 | 8, (360, 76))
    }

    /// Uma região vazia deixa os cliques passarem; sem região, a superfície toda os recebe.
    fn deixar_passar(&mut self, s: Id, passa: bool) -> io::Result<()> {
        if !passa {
            return self.wl.pedir(s, 5, &[U(0)]);
        }
        let r = self.wl.novo(Tipo::Regiao);
        self.wl.pedir(self.g.compositor, 1, &[U(r)])?;
        self.wl.pedir(s, 5, &[U(r)])?;
        self.wl.pedir(r, 0, &[])
    }

    // Foto da tela, para a lupa, o desfoque e o borrão

    fn fotografar(&mut self) -> io::Result<()> {
        if self.g.copiador == 0 || self.monitores.is_empty() {
            return self.mostrar_com(vec![]);
        }
        for m in &self.monitores {
            let id = self.wl.novo(Tipo::Copia);
            self.wl.pedir(self.g.copiador, 0, &[U(id), I(0), U(m.id)])?;
            self.copias.push(Copia {
                id, monitor: m.id, buffer: 0, memoria: None, formato: 0, w: 0, h: 0, passo: 0,
                invertida: false, pronta: None,
            });
        }
        Ok(())
    }

    fn largar_fotos(&mut self) -> io::Result<()> {
        self.foto_em = None;
        for c in std::mem::take(&mut self.copias) {
            self.wl.pedir(c.id, 1, &[])?;
            if c.buffer != 0 {
                self.wl.pedir(c.buffer, 0, &[])?;
            }
        }
        Ok(())
    }

    fn evento_da_copia(&mut self, mut e: Evento) -> io::Result<()> {
        let Some(i) = self.copias.iter().position(|c| c.id == e.de) else { return Ok(()) };
        let monitor = self.copias[i].monitor;
        let giro = self.monitores.iter().find(|m| m.id == monitor).map_or(0, |m| m.giro);
        let c = &mut self.copias[i];
        match e.codigo {
            0 => {
                c.formato = e.u();
                (c.w, c.h, c.passo) = (e.u() as usize, e.u() as usize, e.u() as usize);
                if self.versao_copia < 3 {
                    self.copiar(i)?;
                }
            }
            1 => c.invertida = e.u() & 1 != 0,
            2 => {
                c.pronta = Some(c.imagem(giro));
                self.fotos_prontas()?;
            }
            3 => {
                eprintln!("h100: não consegui copiar a tela");
                c.pronta = Some(None);
                self.fotos_prontas()?;
            }
            6 => self.copiar(i)?,
            _ => {}
        }
        Ok(())
    }

    fn copiar(&mut self, i: usize) -> io::Result<()> {
        let c = &self.copias[i];
        let (id, w, h, passo, formato) = (c.id, c.w, c.h, c.passo, c.formato);
        let memoria = Memoria::nova(passo / 4 * h)?;
        let b = self.buffer(&memoria, w, h, passo, formato)?;
        self.wl.pedir(id, 0, &[U(b)])?;
        let c = &mut self.copias[i];
        (c.buffer, c.memoria) = (b, Some(memoria));
        Ok(())
    }

    fn fotos_prontas(&mut self) -> io::Result<()> {
        if self.copias.iter().any(|c| c.pronta.is_none()) {
            return Ok(());
        }
        let fotos = self.copias.iter_mut().map(|c| (c.monitor, c.pronta.take().flatten())).collect();
        self.largar_fotos()?;
        self.mostrar_com(fotos)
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
                s.quadros.iter_mut().for_each(|q| q.tem = None);
            }
        }
        self.mudar_cursor()
    }

    // Teclas

    /// Manda a tecla para a apresentação. Um clique na janela deixa o foco nela, então no
    /// Niri o foco volta antes para a janela anterior.
    fn tecla(&mut self, t: Tecla) {
        let mut espera = ms(0);
        if self.janela_com_foco {
            if let Some(s) = env::var_os("NIRI_SOCKET") {
                match foco_anterior(Path::new(&s)) {
                    Ok(()) => espera = ms(120),
                    Err(e) => return self.recado(&format!("O Niri não trocou de janela: {e}")),
                }
            }
        }
        self.tecla_em = Some((t, Instant::now() + espera));
    }

    fn enviar_tecla(&mut self, t: Tecla) -> io::Result<()> {
        if self.g.teclados == 0 || self.g.assento == 0 {
            self.recado("Este ambiente gráfico não permite enviar teclas");
            return Ok(());
        }
        // Os códigos são os de um teclado comum: alguns programas olham o código, não o nome.
        let codigo = match t {
            Tecla::Proximo => 109,
            Tecla::Anterior => 104,
            Tecla::Iniciar => 63,
            Tecla::Sair => 1,
        };
        let mut mapa = MAPA_DE_TECLAS.as_bytes().to_vec();
        mapa.push(0);
        let f = sistema::arquivo_com(&mapa)?;
        let v = self.wl.novo(Tipo::TecladoVirtual);
        self.wl.pedir(self.g.teclados, 0, &[U(self.g.assento), U(v)])?;
        self.wl.pedir(v, 0, &[U(1), F(f.as_raw_fd()), U(mapa.len() as u32)])?;
        self.wl.pedir(v, 2, &[U(0), U(0), U(0), U(0)])?;
        let hora = self.inicio.elapsed().as_millis() as u32;
        self.wl.pedir(v, 1, &[U(hora), U(codigo), U(1)])?;
        self.wl.pedir(v, 1, &[U(hora + 1), U(codigo), U(0)])?;
        let r = self.wl.novo(Tipo::Resposta);
        self.wl.pedir(DISPLAY, 0, &[U(r)])?;
        self.teclas_indo.push((r, v));
        Ok(())
    }

    // Desenho

    fn superficie(&mut self, papel: Papel, escala: u32) -> io::Result<Id> {
        let id = self.wl.novo(Tipo::Superficie);
        self.wl.pedir(self.g.compositor, 0, &[U(id)])?;
        let mut partes = vec![];
        let mut janelinha = None;
        if self.g.janelinhas != 0 {
            let j = self.wl.novo(Tipo::Janelinha);
            self.wl.pedir(self.g.janelinhas, 1, &[U(j), U(id)])?;
            partes.push((j, 0));
            janelinha = Some(j);
            if self.g.escalas != 0 {
                let e = self.wl.novo(Tipo::Escala);
                self.wl.pedir(self.g.escalas, 1, &[U(e), U(id)])?;
                partes.push((e, 0));
            }
        }
        self.superficies.push(Superficie {
            id, papel, partes, janelinha, w: 0, h: 0,
            // Sem o recurso de ajustar o tamanho, a imagem precisa ter um ponto por ponto.
            escala: if janelinha.is_some() { escala.max(120) } else { 120 },
            quadros: vec![], pronta: false, suja: true, espera: None, mostrado: None,
        });
        Ok(id)
    }

    fn destruir(&mut self, id: Id) -> io::Result<()> {
        let Some(i) = self.superficies.iter().position(|s| s.id == id) else { return Ok(()) };
        let s = self.superficies.remove(i);
        for (parte, codigo) in s.partes {
            self.wl.pedir(parte, codigo, &[])?;
        }
        self.wl.pedir(s.id, 0, &[])?;
        for q in s.quadros {
            self.wl.pedir(q.id, 0, &[])?;
        }
        if self.mouse_em == id {
            self.mouse_em = 0;
        }
        Ok(())
    }

    fn buffer(&mut self, m: &Memoria, w: usize, h: usize, passo: usize, formato: u32) -> io::Result<Id> {
        let pool = self.wl.novo(Tipo::Pool);
        self.wl.pedir(self.g.shm, 0, &[U(pool), F(m.arquivo.as_raw_fd()), I((passo * h) as i32)])?;
        let b = self.wl.novo(Tipo::Buffer);
        self.wl.pedir(pool, 0, &[U(b), I(0), I(w as i32), I(h as i32), I(passo as i32), U(formato)])?;
        self.wl.pedir(pool, 1, &[])?;
        Ok(b)
    }

    fn pintar(&mut self) -> io::Result<()> {
        for i in 0..self.superficies.len() {
            let s = &self.superficies[i];
            if s.pronta && s.suja && s.espera.is_none() && s.w > 0 && s.h > 0 {
                self.pintar_uma(i)?;
            }
        }
        Ok(())
    }

    fn pintar_uma(&mut self, i: usize) -> io::Result<()> {
        let s = &mut self.superficies[i];
        let pontos = |n: i32| ((n as u32 * s.escala + 60) / 120) as usize;
        let (w, h) = (pontos(s.w), pontos(s.h));
        // Joga fora as imagens livres de outro tamanho.
        let (velhos, bons): (Vec<_>, Vec<_>) =
            std::mem::take(&mut s.quadros).into_iter().partition(|q| q.livre && (q.w, q.h) != (w, h));
        s.quadros = bons;
        for q in velhos {
            self.wl.pedir(q.id, 0, &[])?;
        }
        let s = &self.superficies[i];
        let k = match s.quadros.iter().position(|q| q.livre) {
            Some(k) => k,
            None if s.quadros.len() >= 3 => return Ok(()), // espera uma ficar livre
            None => {
                let memoria = Memoria::nova(w * h)?;
                let formato = matches!(s.papel, Papel::Janela) as u32; // 1: sem transparência
                let id = self.buffer(&memoria, w, h, w * 4, formato)?;
                let q = Quadro { id, memoria, w, h, livre: true, tem: None };
                self.superficies[i].quadros.push(q);
                self.superficies[i].quadros.len() - 1
            }
        };

        let s = &mut self.superficies[i];
        let escala = s.escala as f32 / 120.0;
        let q = &mut s.quadros[k];
        let mut t = Tela::nova(q.memoria.pontos(), w, h, escala);
        let mut dano = None;
        // Mudou quem recebe os cliques: verdadeiro se eles passam.
        let mut regiao = None;
        match &s.papel {
            Papel::Janela => self.janela.desenhar(&mut t, &mut self.fontes, &self.visao),
            Papel::Aviso { titulo, texto, .. } => {
                let r = ret(0.0, 0.0, s.w as f32, s.h as f32);
                t.limpar(0);
                t.caixa(r, 14.0, opaca(0x26262B));
                t.texto(&mut self.fontes.forte, titulo, 18.0, 32.0, 16.0, opaca(0xFFFFFF), Lado::Esquerda);
                t.texto(&mut self.fontes.normal, texto, 18.0, 55.0, 14.0, opaca(0xD8D8DE), Lado::Esquerda);
            }
            Papel::Efeito { monitor, foto, ponto, passa } => {
                let Some(cena) = &self.cena else { return Ok(()) };
                let Some(m) = self.monitores.iter_mut().find(|m| m.id == *monitor) else { return Ok(()) };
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
                    return Ok(());
                }
                if let Some(r) = d.diferenca(&q.tem, &m.riscos) {
                    t.cortar(r);
                }
                palco::pintar(&mut t, &mut self.fontes, &d, &mut m.riscos, foto.as_ref(), self.onda_em, agora);
                if *passa == cena.segura_o_mouse() {
                    regiao = Some(!*passa);
                }
                q.tem = Some(d.clone());
                s.mostrado = Some(d);
            }
        }
        if let (Some(nova), Papel::Efeito { passa, .. }) = (regiao, &mut s.papel) {
            *passa = nova;
        }
        q.livre = false;
        s.suja = false;
        let (id, quadro, janelinha, lw, lh) = (s.id, q.id, s.janelinha, s.w, s.h);
        // Uma folga em volta cobre os arredondamentos.
        let toda = ret(0.0, 0.0, w as f32, h as f32);
        let d = dano.map_or(toda, |r| {
            ret(r.x * escala, r.y * escala, r.w * escala, r.h * escala).menor(-2.0).corte(&toda)
        });
        if let Some(passa) = regiao {
            self.deixar_passar(id, passa)?;
        }
        self.wl.pedir(id, 1, &[U(quadro), I(0), I(0)])?;
        self.wl.pedir(id, 9, &[I(d.x as i32), I(d.y as i32), I(d.w.ceil() as i32 + 1), I(d.h.ceil() as i32 + 1)])?;
        if let Some(j) = janelinha {
            self.wl.pedir(j, 2, &[I(lw), I(lh)])?;
        }
        let r = self.wl.novo(Tipo::Resposta);
        self.wl.pedir(id, 3, &[U(r)])?;
        self.wl.pedir(id, 6, &[])?;
        self.superficies[i].espera = Some(r);
        Ok(())
    }

    // Mensagens do compositor

    fn evento(&mut self, mut e: Evento) -> io::Result<()> {
        match (e.tipo, e.codigo) {
            (Tipo::Registro, 0) => {
                let (nome, interface, versao) = (e.u(), e.s(), e.u());
                self.anunciado(e.de, nome, &interface, versao)?;
            }
            (Tipo::Registro, 1) => {
                let nome = e.u();
                self.monitores.retain(|m| m.nome != nome);
            }
            (Tipo::Resposta, 0) => {
                for s in &mut self.superficies {
                    if s.espera == Some(e.de) {
                        s.espera = None;
                    }
                }
                if let Some(i) = self.teclas_indo.iter().position(|t| t.0 == e.de) {
                    let (_, teclado) = self.teclas_indo.remove(i);
                    self.wl.pedir(teclado, 3, &[])?;
                }
            }
            (Tipo::Buffer, 0) => {
                for q in self.superficies.iter_mut().flat_map(|s| &mut s.quadros) {
                    q.livre |= q.id == e.de;
                }
            }
            (Tipo::Monitor, 0) => {
                // Posição, medidas, tipo de ponto, marca e modelo vêm antes.
                for _ in 0..5 {
                    e.u();
                }
                e.s();
                e.s();
                let giro = e.u();
                if let Some(m) = self.monitores.iter_mut().find(|m| m.id == e.de) {
                    m.giro = giro;
                }
            }
            (Tipo::Monitor, 3) => {
                let escala = e.i();
                if let Some(m) = self.monitores.iter_mut().find(|m| m.id == e.de) {
                    m.escala = escala.max(1);
                }
            }
            // Chegou depois de a superfície fechar: responder derrubaria a conexão.
            (Tipo::XdgSuperficie | Tipo::Camada, 0) if self.dona(e.de).is_none() => {}
            (Tipo::WmBase, 0) => {
                let n = e.u();
                self.wl.pedir(e.de, 3, &[U(n)])?;
            }
            (Tipo::XdgSuperficie, 0) => {
                let n = e.u();
                self.wl.pedir(e.de, 4, &[U(n)])?;
                if let Some(s) = self.dona(e.de) {
                    (s.pronta, s.suja) = (true, true);
                }
            }
            (Tipo::Toplevel, 0) => {
                let (w, h) = (e.i(), e.i());
                if let Some(s) = self.dona(e.de) {
                    if w > 0 {
                        s.w = w;
                    }
                    if h > 0 {
                        s.h = h;
                    }
                }
            }
            (Tipo::Toplevel, 1) => self.fechar_janela(),
            (Tipo::Camada, 0) => {
                let (n, w, h) = (e.u(), e.i(), e.i());
                self.wl.pedir(e.de, 6, &[U(n)])?;
                if let Some(s) = self.dona(e.de) {
                    (s.w, s.h, s.pronta, s.suja) = (w, h, true, true);
                }
            }
            (Tipo::Camada, 1) => {
                if let Some(id) = self.dona(e.de).map(|s| s.id) {
                    self.destruir(id)?;
                }
            }
            (Tipo::Escala, 0) => {
                let escala = e.u();
                if let Some(s) = self.dona(e.de).filter(|s| s.escala != escala) {
                    (s.escala, s.suja) = (escala, true);
                }
            }
            (Tipo::Copia, _) => self.evento_da_copia(e)?,
            (Tipo::Assento, 0) => {
                let tem = e.u();
                self.aparelhos_de_entrada(tem)?;
            }
            (Tipo::Ponteiro, _) => self.mouse(e)?,
            (Tipo::Teclado, _) => self.teclado(e),
            _ => {}
        }
        Ok(())
    }

    /// A superfície a que um objeto pertence.
    fn dona(&mut self, parte: Id) -> Option<&mut Superficie> {
        self.superficies.iter_mut().find(|s| s.partes.iter().any(|p| p.0 == parte))
    }

    fn anunciado(&mut self, registro: Id, nome: u32, interface: &str, versao: u32) -> io::Result<()> {
        let (tipo, maxima) = match interface {
            "wl_compositor" => (Tipo::Compositor, 4),
            "wl_shm" => (Tipo::Shm, 1),
            "wl_seat" => (Tipo::Assento, 3),
            "wl_output" => (Tipo::Monitor, 2),
            "xdg_wm_base" => (Tipo::WmBase, 1),
            "zwlr_layer_shell_v1" => (Tipo::Camadas, 1),
            "zwlr_screencopy_manager_v1" => (Tipo::Copiador, 3),
            "zwp_virtual_keyboard_manager_v1" => (Tipo::TecladosVirtuais, 1),
            "wp_viewporter" => (Tipo::Janelinhas, 1),
            "wp_fractional_scale_manager_v1" => (Tipo::Escalas, 1),
            "wp_cursor_shape_manager_v1" => (Tipo::Cursores, 1),
            _ => return Ok(()),
        };
        let versao = versao.min(maxima);
        let id = self.wl.novo(tipo);
        self.wl.pedir(registro, 0, &[U(nome), S(interface), U(versao), U(id)])?;
        match tipo {
            Tipo::Compositor => self.g.compositor = id,
            Tipo::Shm => self.g.shm = id,
            Tipo::Assento => self.g.assento = id,
            Tipo::WmBase => self.g.wm = id,
            Tipo::Camadas => self.g.camadas = id,
            Tipo::Copiador => (self.g.copiador, self.versao_copia) = (id, versao),
            Tipo::TecladosVirtuais => self.g.teclados = id,
            Tipo::Janelinhas => self.g.janelinhas = id,
            Tipo::Escalas => self.g.escalas = id,
            Tipo::Cursores => self.g.cursores = id,
            _ => self.monitores.push(Monitor { id, nome, escala: 1, giro: 0, riscos: Riscos::default() }),
        }
        Ok(())
    }

    /// Mouse e teclado podem chegar e sair a qualquer hora: o receptor do H100 é os dois.
    fn aparelhos_de_entrada(&mut self, tem: u32) -> io::Result<()> {
        let assento = self.g.assento;
        if tem & 1 != 0 && self.ponteiro == 0 {
            self.ponteiro = self.wl.novo(Tipo::Ponteiro);
            self.wl.pedir(assento, 0, &[U(self.ponteiro)])?;
        } else if tem & 1 == 0 && self.ponteiro != 0 {
            if self.cursor != 0 {
                self.wl.pedir(self.cursor, 0, &[])?;
            }
            self.wl.pedir(self.ponteiro, 1, &[])?;
            (self.ponteiro, self.cursor, self.mouse_em) = (0, 0, 0);
        }
        if tem & 2 != 0 && self.teclado == 0 {
            self.teclado = self.wl.novo(Tipo::Teclado);
            self.wl.pedir(assento, 1, &[U(self.teclado)])?;
        } else if tem & 2 == 0 && self.teclado != 0 {
            self.wl.pedir(self.teclado, 0, &[])?;
            (self.teclado, self.janela_com_foco) = (0, false);
        }
        Ok(())
    }

    fn mudar_cursor(&mut self) -> io::Result<()> {
        let id = self.mouse_em;
        let Some(s) = self.superficies.iter().find(|s| s.id == id) else { return Ok(()) };
        let forma = match (&s.papel, &self.cena) {
            (Papel::Janela, _) if self.janela.sobre_botao(&self.visao) => 4,
            (Papel::Efeito { .. }, Some(c)) => match c.apoio {
                Some(Apoio::Borrao) => 8, // uma cruz
                None if !c.preta && c.config.cursor => 1,
                _ => 0, // o próprio efeito mostra o lugar
            },
            _ => 1,
        };
        if forma == 0 {
            return self.wl.pedir(self.ponteiro, 0, &[U(self.entrada), U(0), I(0), I(0)]);
        }
        if self.cursor == 0 && self.g.cursores != 0 {
            self.cursor = self.wl.novo(Tipo::Cursor);
            self.wl.pedir(self.g.cursores, 1, &[U(self.cursor), U(self.ponteiro)])?;
        }
        if self.cursor != 0 {
            self.wl.pedir(self.cursor, 1, &[U(self.entrada), U(forma)])?;
        }
        Ok(())
    }

    fn mouse(&mut self, mut e: Evento) -> io::Result<()> {
        match e.codigo {
            0 => {
                (self.entrada, self.mouse_em) = (e.u(), e.u());
                self.andou(e.f(), e.f());
                self.mudar_cursor()?;
            }
            1 => {
                let (_, id) = (e.u(), e.u());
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
            2 => {
                e.u();
                let antes = self.janela.sobre_botao(&self.visao);
                self.andou(e.f(), e.f());
                if antes != self.janela.sobre_botao(&self.visao) {
                    self.mudar_cursor()?;
                }
            }
            3 => {
                let (serie, _, botao, apertou) = (e.u(), e.u(), e.u(), e.u() == 1);
                self.clique(serie, botao, apertou)?;
            }
            4 => {
                let (_, eixo, quanto) = (e.u(), e.u(), e.f());
                if eixo == 0 && self.mouse_na_janela() {
                    self.janela.rolar(quanto * 3.0);
                    self.sujar_janela();
                }
            }
            _ => {}
        }
        Ok(())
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

    fn clique(&mut self, serie: u32, botao: u32, apertou: bool) -> io::Result<()> {
        if !self.mouse_na_janela() {
            if self.mouse_em != 0 {
                self.clique_no_efeito(botao, apertou);
            }
            return Ok(());
        }
        if botao != BOTAO_ESQUERDO {
            return Ok(());
        }
        if apertou {
            let (em_algo, acao) = self.janela.apertar(&self.visao);
            if let Some((a, v)) = acao {
                self.agir(a, v);
            }
            if !em_algo {
                let top = self.janela_aberta().map_or(0, |s| s.partes[0].0);
                self.wl.pedir(top, 5, &[U(self.g.assento), U(serie)])?;
            }
        } else if let Some(a) = self.janela.soltar(&self.visao) {
            self.agir(a, 0.0);
        }
        self.sujar_janela();
        Ok(())
    }

    fn clique_no_efeito(&mut self, botao: u32, apertou: bool) {
        // O risco vai até o último lugar do ponteiro antes de o botão mudar.
        self.riscar(Instant::now());
        if !apertou {
            self.apertado &= botao != BOTAO_ESQUERDO;
        } else if self.controle.preta {
            self.controle.preta = false;
        } else {
            match self.controle.apoio {
                Some(a) if !a.desenha() || botao == BOTAO_DIREITO => self.controle.apoio = None,
                Some(Apoio::Marcar | Apoio::Quadro) if botao == BOTAO_DO_MEIO => self.limpar(),
                Some(_) => self.apertado |= botao == BOTAO_ESQUERDO,
                None => self.onda_em = Some(Instant::now()),
            }
        }
        self.riscar(Instant::now());
    }

    fn teclado(&mut self, mut e: Evento) {
        match e.codigo {
            1 | 2 => {
                let (_, id) = (e.u(), e.u());
                let nossa = self.janela_aberta().is_some_and(|s| s.id == id);
                self.janela_com_foco = e.codigo == 1 && nossa;
                self.shift = false;
            }
            3 => {
                let (_, _, codigo, apertou) = (e.u(), e.u(), e.u(), e.u() == 1);
                if codigo == 42 || codigo == 54 {
                    self.shift = apertou;
                } else if apertou && self.janela_com_foco {
                    if let Some(a) = self.janela.tecla(codigo, self.shift, &self.visao) {
                        self.agir(a, 0.0);
                    }
                    self.sujar_janela();
                }
            }
            _ => {}
        }
    }
}

impl Copia {
    /// Passa a foto para o nosso formato de cor e a deixa em pé.
    fn imagem(&mut self, giro: u32) -> Option<Imagem> {
        const XBGR: u32 = 0x3432_4258;
        const ABGR: u32 = 0x3432_4241;
        let (w, h, linha) = (self.w, self.h, self.passo / 4);
        if ![0, 1, XBGR, ABGR].contains(&self.formato) || linha < w {
            eprintln!("h100: formato de foto desconhecido: {:#x}", self.formato);
            return None;
        }
        let origem = self.memoria.as_mut()?.pontos();
        let mut pontos = Vec::with_capacity(w * h);
        for y in 0..h {
            let y = if self.invertida { h - 1 - y } else { y };
            pontos.extend_from_slice(&origem[y * linha..y * linha + w]);
        }
        if self.formato > 1 {
            for p in &mut pontos {
                *p = *p & 0xFF00_FF00 | (*p & 0xFF) << 16 | (*p >> 16 & 0xFF);
            }
        }
        Some(Imagem { w, h, pontos }.em_pe(giro))
    }
}

/// Um teclado com as quatro teclas que usamos, nos códigos de sempre (os do Linux mais 8).
const MAPA_DE_TECLAS: &str = r#"xkb_keymap {
xkb_keycodes "h100" { minimum = 8; maximum = 255; <ESC> = 9; <FK05> = 71; <PGUP> = 112; <PGDN> = 117; };
xkb_types "h100" { include "complete" };
xkb_compatibility "h100" { include "complete" };
xkb_symbols "h100" {
key <ESC> { [ Escape ] };
key <FK05> { [ F5 ] };
key <PGUP> { [ Prior ] };
key <PGDN> { [ Next ] };
};
};
"#;

/// O retângulo entre onde o arrasto começou e onde está.
fn trecho(c: &Caneta) -> Ret {
    let ((ax, ay), (bx, by)) = (c.inicio, c.ultimo);
    ret(ax.min(bx), ay.min(by), (ax - bx).abs(), (ay - by).abs())
}

/// Arredonda para cima, para a contagem começar no valor cheio.
fn segundos_ate(fim: Instant, agora: Instant) -> u64 {
    fim.saturating_duration_since(agora).as_millis().div_ceil(1000) as u64
}

/// Pede ao Niri para devolver o foco à janela usada antes.
fn foco_anterior(soquete: &Path) -> io::Result<()> {
    let mut s = UnixStream::connect(soquete)?;
    s.set_read_timeout(Some(ms(500)))?;
    s.write_all(b"{\"Action\":{\"FocusWindowPrevious\":{}}}\n")?;
    let mut resposta = String::new();
    BufReader::new(s).read_line(&mut resposta)?;
    match resposta.starts_with("{\"Ok\"") {
        true => Ok(()),
        false => Err(io::Error::other(resposta.trim().to_string())),
    }
}

/// Toca dois bipes, se o sistema tiver um tocador. O som é gerado aqui.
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
    let arquivo = caminho_do_soquete().with_extension("wav");
    if fs::write(&arquivo, wav).is_err() {
        return;
    }
    for tocador in ["pw-play", "paplay", "aplay"] {
        let p = Command::new(tocador).arg(&arquivo).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        if let Ok(mut p) = p {
            std::thread::spawn(move || p.wait());
            return;
        }
    }
}
