//! A parte do Linux com Wayland.

use super::*;
use crate::sistema::{self, Memoria};
use crate::wayland::{Arg, Conexao, Evento, Tipo, DISPLAY};
use crate::APP_ID;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, fs};

pub use crate::wayland::Id;
use Arg::{F, I, S, U};

pub struct Sistema {
    wl: Conexao,
    g: Globais,
    versao_copia: u32,
    ponteiro: Id,
    cursor: Id,
    teclado: Id,
    /// O número do último evento de entrada do mouse.
    entrada: u32,
    ouvido: UnixListener,
    copias: Vec<Copia>,
    /// Teclados virtuais à espera de o compositor ler a tecla.
    teclas_indo: Vec<(Id, Id)>,
    inicio: Instant,
}

/// O que cada superfície tem no compositor.
#[derive(Default)]
pub struct Parte {
    /// Objetos ligados a ela, na ordem de destruir, com o código do pedido de destruição.
    partes: Vec<(Id, u16)>,
    janelinha: Option<Id>,
    quadros: Vec<Quadro>,
    /// O compositor avisa por aqui quando vale desenhar de novo.
    espera: Option<Id>,
}

impl Parte {
    pub fn esperando(&self) -> bool {
        self.espera.is_some()
    }

    /// O que está desenhado não vale mais.
    pub fn refazer(&mut self) {
        self.quadros.iter_mut().for_each(|q| q.tem = None);
    }
}

pub struct ParteDoMonitor {
    nome: u32,
    /// Giro da tela, de 0 a 7, como no Wayland.
    giro: u32,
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
    app.salvar_se_mudou()?;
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

impl App {
    fn novo(ouvido: UnixListener) -> io::Result<Self> {
        let wl = Conexao::abrir().map_err(|e| {
            io::Error::new(e.kind(), format!("não achei uma sessão Wayland aberta ({e})"))
        })?;
        let so = Sistema {
            wl, g: Globais::default(), versao_copia: 1, ponteiro: 0, cursor: 0, teclado: 0,
            entrada: 0, ouvido, copias: vec![], teclas_indo: vec![], inicio: Instant::now(),
        };
        let mut app = App::com(so, Bandeja::abrir().ok());
        let registro = app.so.wl.novo(Tipo::Registro);
        app.so.wl.pedir(DISPLAY, 1, &[U(registro)])?;
        app.ida_e_volta()?;
        if app.so.g.compositor == 0 || app.so.g.shm == 0 || app.so.g.wm == 0 {
            return Err(io::Error::other("este ambiente gráfico não tem o básico do Wayland"));
        }
        app.ida_e_volta()?; // detalhes dos monitores, do mouse e do teclado
        Ok(app)
    }

    /// Espera o compositor terminar o que já foi pedido.
    fn ida_e_volta(&mut self) -> io::Result<()> {
        let id = self.so.wl.novo(Tipo::Resposta);
        self.so.wl.pedir(DISPLAY, 0, &[U(id)])?;
        self.so.wl.enviar()?;
        loop {
            while let Some(e) = self.so.wl.proximo_evento()? {
                if e.de == id {
                    return Ok(());
                }
                self.evento(e)?;
            }
            sistema::esperar(&[self.so.wl.fd()], 5000)?;
            self.so.wl.receber()?;
        }
    }

    fn laco(&mut self) -> io::Result<()> {
        while !self.sair {
            self.volta()?;
            self.so.wl.enviar()?;
            // O sistema pula os que valem -1.
            let fds = [
                self.so.wl.fd(), self.so.ouvido.as_raw_fd(), self.porta.as_ref().map_or(-1, |p| p.fd()),
                self.bandeja.as_ref().map_or(-1, |b| b.fd()),
            ];
            let prontos = sistema::esperar(&fds, self.folga())?;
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
                self.so.wl.receber()?;
                while let Some(e) = self.so.wl.proximo_evento()? {
                    self.evento(e)?;
                }
            }
        }
        Ok(())
    }

    fn ouvir(&mut self) {
        while let Ok((s, _)) = self.so.ouvido.accept() {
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

    pub(super) fn mostra_efeitos(&self) -> bool {
        self.so.g.camadas != 0
    }

    /// O que este ambiente gráfico não deixa fazer.
    pub(super) fn faltas(&self) -> Vec<&'static str> {
        let mut faltas = vec![];
        if !self.mostra_efeitos() {
            faltas.push("mostrar os efeitos");
        }
        if self.so.g.teclados == 0 {
            faltas.push("enviar teclas");
        }
        if self.mostra_efeitos() && self.so.g.copiador == 0 {
            faltas.push("usar a lupa e o desfoque");
        }
        faltas
    }

    pub(super) fn fotos_indo(&self) -> bool {
        !self.so.copias.is_empty()
    }

    /// O Wayland não deixa trazer uma janela para a frente: é preciso abrir outra.
    pub(super) fn trazer_janela(&mut self) -> bool {
        false
    }

    pub(super) fn abrir_janela(&mut self) -> io::Result<()> {
        let s = self.superficie(Papel::Janela, 120)?;
        let xdg = self.so.wl.novo(Tipo::XdgSuperficie);
        self.so.wl.pedir(self.so.g.wm, 2, &[U(xdg), U(s)])?;
        let top = self.so.wl.novo(Tipo::Toplevel);
        self.so.wl.pedir(xdg, 1, &[U(top)])?;
        self.so.wl.pedir(top, 2, &[S("Apresentador H100")])?;
        self.so.wl.pedir(top, 3, &[S(APP_ID)])?;
        self.so.wl.pedir(top, 8, &[I(420), I(420)])?;
        self.so.wl.pedir(s, 6, &[])?;
        let sup = self.superficies.last_mut().unwrap();
        sup.parte.partes.splice(0..0, [(top, 0), (xdg, 0)]);
        (sup.w, sup.h) = (592, 800);
        Ok(())
    }

    pub(super) fn abrir_efeito(&mut self, monitor: Id, papel: Papel) -> io::Result<()> {
        let escala = self.monitores.iter().find(|m| m.id == monitor).map_or(120, |m| m.escala);
        let s = self.superficie(papel, escala)?;
        // Ancorada nos quatro lados, por cima de tudo.
        self.camada(s, monitor, "h100-efeitos", 15, (0, 0))
    }

    pub(super) fn abrir_aviso(&mut self, papel: Papel) -> io::Result<()> {
        let s = self.superficie(papel, self.monitores.first().map_or(120, |m| m.escala))?;
        self.deixar_passar(s, true)?;
        self.camada(s, 0, "h100-aviso", 1 | 8, (360, 76))
    }

    fn camada(&mut self, s: Id, monitor: Id, nome: &str, ancora: u32, (w, h): (u32, u32)) -> io::Result<()> {
        let c = self.so.wl.novo(Tipo::Camada);
        self.so.wl.pedir(self.so.g.camadas, 0, &[U(c), U(s), U(monitor), U(3), S(nome)])?;
        self.so.wl.pedir(c, 0, &[U(w), U(h)])?;
        self.so.wl.pedir(c, 1, &[U(ancora)])?;
        self.so.wl.pedir(c, 2, &[I(-1)])?;
        if w > 0 {
            self.so.wl.pedir(c, 3, &[I(16), I(16), I(16), I(16)])?;
        }
        self.so.wl.pedir(s, 6, &[])?;
        self.superficies.last_mut().unwrap().parte.partes.insert(0, (c, 7));
        Ok(())
    }

    /// Uma região vazia deixa os cliques passarem; sem região, a superfície toda os recebe.
    fn deixar_passar(&mut self, s: Id, passa: bool) -> io::Result<()> {
        if !passa {
            return self.so.wl.pedir(s, 5, &[U(0)]);
        }
        let r = self.so.wl.novo(Tipo::Regiao);
        self.so.wl.pedir(self.so.g.compositor, 1, &[U(r)])?;
        self.so.wl.pedir(s, 5, &[U(r)])?;
        self.so.wl.pedir(r, 0, &[])
    }

    // Foto da tela, para a lupa, o desfoque e o borrão

    pub(super) fn fotografar(&mut self) -> io::Result<()> {
        if self.so.g.copiador == 0 || self.monitores.is_empty() {
            return self.mostrar_com(vec![]);
        }
        for m in &self.monitores {
            let id = self.so.wl.novo(Tipo::Copia);
            self.so.wl.pedir(self.so.g.copiador, 0, &[U(id), I(0), U(m.id)])?;
            self.so.copias.push(Copia {
                id, monitor: m.id, buffer: 0, memoria: None, formato: 0, w: 0, h: 0, passo: 0,
                invertida: false, pronta: None,
            });
        }
        Ok(())
    }

    pub(super) fn largar_fotos(&mut self) -> io::Result<()> {
        self.foto_em = None;
        for c in std::mem::take(&mut self.so.copias) {
            self.so.wl.pedir(c.id, 1, &[])?;
            if c.buffer != 0 {
                self.so.wl.pedir(c.buffer, 0, &[])?;
            }
        }
        Ok(())
    }

    fn evento_da_copia(&mut self, mut e: Evento) -> io::Result<()> {
        let Some(i) = self.so.copias.iter().position(|c| c.id == e.de) else { return Ok(()) };
        let monitor = self.so.copias[i].monitor;
        let giro = self.monitores.iter().find(|m| m.id == monitor).map_or(0, |m| m.parte.giro);
        let c = &mut self.so.copias[i];
        match e.codigo {
            0 => {
                c.formato = e.u();
                (c.w, c.h, c.passo) = (e.u() as usize, e.u() as usize, e.u() as usize);
                if self.so.versao_copia < 3 {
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
        let c = &self.so.copias[i];
        let (id, w, h, passo, formato) = (c.id, c.w, c.h, c.passo, c.formato);
        let memoria = Memoria::nova(passo / 4 * h)?;
        let b = self.buffer(&memoria, w, h, passo, formato)?;
        self.so.wl.pedir(id, 0, &[U(b)])?;
        let c = &mut self.so.copias[i];
        (c.buffer, c.memoria) = (b, Some(memoria));
        Ok(())
    }

    fn fotos_prontas(&mut self) -> io::Result<()> {
        if self.so.copias.iter().any(|c| c.pronta.is_none()) {
            return Ok(());
        }
        let fotos = self.so.copias.iter_mut().map(|c| (c.monitor, c.pronta.take().flatten())).collect();
        self.largar_fotos()?;
        self.mostrar_com(fotos)
    }

    /// Devolve o foco à janela anterior. Diz quanto esperar por ela; None: aqui não dá.
    pub(super) fn devolver_foco(&mut self) -> io::Result<Option<Duration>> {
        let Some(s) = env::var_os("NIRI_SOCKET") else { return Ok(None) };
        foco_anterior(Path::new(&s))?;
        Ok(Some(ms(120)))
    }

    pub(super) fn enviar_tecla(&mut self, t: Tecla) -> io::Result<()> {
        if self.so.g.teclados == 0 || self.so.g.assento == 0 {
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
        let v = self.so.wl.novo(Tipo::TecladoVirtual);
        self.so.wl.pedir(self.so.g.teclados, 0, &[U(self.so.g.assento), U(v)])?;
        self.so.wl.pedir(v, 0, &[U(1), F(f.as_raw_fd()), U(mapa.len() as u32)])?;
        self.so.wl.pedir(v, 2, &[U(0), U(0), U(0), U(0)])?;
        let hora = self.so.inicio.elapsed().as_millis() as u32;
        self.so.wl.pedir(v, 1, &[U(hora), U(codigo), U(1)])?;
        self.so.wl.pedir(v, 1, &[U(hora + 1), U(codigo), U(0)])?;
        let r = self.so.wl.novo(Tipo::Resposta);
        self.so.wl.pedir(DISPLAY, 0, &[U(r)])?;
        self.so.teclas_indo.push((r, v));
        Ok(())
    }

    fn superficie(&mut self, papel: Papel, escala: u32) -> io::Result<Id> {
        let id = self.so.wl.novo(Tipo::Superficie);
        self.so.wl.pedir(self.so.g.compositor, 0, &[U(id)])?;
        let mut partes = vec![];
        let mut janelinha = None;
        if self.so.g.janelinhas != 0 {
            let j = self.so.wl.novo(Tipo::Janelinha);
            self.so.wl.pedir(self.so.g.janelinhas, 1, &[U(j), U(id)])?;
            partes.push((j, 0));
            janelinha = Some(j);
            if self.so.g.escalas != 0 {
                let e = self.so.wl.novo(Tipo::Escala);
                self.so.wl.pedir(self.so.g.escalas, 1, &[U(e), U(id)])?;
                partes.push((e, 0));
            }
        }
        self.superficies.push(Superficie {
            id, papel, w: 0, h: 0,
            // Sem o recurso de ajustar o tamanho, a imagem precisa ter um ponto por ponto.
            escala: if janelinha.is_some() { escala.max(120) } else { 120 },
            parte: Parte { partes, janelinha, ..Parte::default() },
            pronta: false, suja: true, mostrado: None,
        });
        Ok(id)
    }

    pub(super) fn destruir(&mut self, id: Id) -> io::Result<()> {
        let Some(i) = self.superficies.iter().position(|s| s.id == id) else { return Ok(()) };
        let s = self.superficies.remove(i);
        for (parte, codigo) in s.parte.partes {
            self.so.wl.pedir(parte, codigo, &[])?;
        }
        self.so.wl.pedir(s.id, 0, &[])?;
        for q in s.parte.quadros {
            self.so.wl.pedir(q.id, 0, &[])?;
        }
        if self.mouse_em == id {
            self.mouse_em = 0;
        }
        Ok(())
    }

    fn buffer(&mut self, m: &Memoria, w: usize, h: usize, passo: usize, formato: u32) -> io::Result<Id> {
        let pool = self.so.wl.novo(Tipo::Pool);
        self.so.wl.pedir(self.so.g.shm, 0, &[U(pool), F(m.arquivo.as_raw_fd()), I((passo * h) as i32)])?;
        let b = self.so.wl.novo(Tipo::Buffer);
        self.so.wl.pedir(pool, 0, &[U(b), I(0), I(w as i32), I(h as i32), I(passo as i32), U(formato)])?;
        self.so.wl.pedir(pool, 1, &[])?;
        Ok(b)
    }

    pub(super) fn pintar_uma(&mut self, i: usize) -> io::Result<()> {
        let s = &mut self.superficies[i];
        let pontos = |n: i32| ((n as u32 * s.escala + 60) / 120) as usize;
        let (w, h) = (pontos(s.w), pontos(s.h));
        // Joga fora as imagens livres de outro tamanho.
        let (velhos, bons): (Vec<_>, Vec<_>) = std::mem::take(&mut s.parte.quadros).into_iter()
            .partition(|q| q.livre && (q.w, q.h) != (w, h));
        s.parte.quadros = bons;
        for q in velhos {
            self.so.wl.pedir(q.id, 0, &[])?;
        }
        let s = &mut self.superficies[i];
        let mut q = match s.parte.quadros.iter().position(|q| q.livre) {
            Some(k) => s.parte.quadros.remove(k),
            None if s.parte.quadros.len() >= 3 => return Ok(()), // espera uma ficar livre
            None => {
                let formato = matches!(s.papel, Papel::Janela) as u32; // 1: sem transparência
                let memoria = Memoria::nova(w * h)?;
                let id = self.buffer(&memoria, w, h, w * 4, formato)?;
                Quadro { id, memoria, w, h, livre: true, tem: None }
            }
        };
        let mudou = self.compor(i, q.memoria.pontos(), (w, h), &mut q.tem);
        q.livre = mudou.is_none();
        let quadro = q.id;
        let s = &mut self.superficies[i];
        s.parte.quadros.push(q);
        let Some((d, regiao)) = mudou else { return Ok(()) };
        let (id, janelinha, lw, lh) = (s.id, s.parte.janelinha, s.w, s.h);
        if let Some(passa) = regiao {
            self.deixar_passar(id, passa)?;
        }
        self.so.wl.pedir(id, 1, &[U(quadro), I(0), I(0)])?;
        self.so.wl.pedir(id, 9, &[I(d.x as i32), I(d.y as i32), I(d.w.ceil() as i32 + 1), I(d.h.ceil() as i32 + 1)])?;
        if let Some(j) = janelinha {
            self.so.wl.pedir(j, 2, &[I(lw), I(lh)])?;
        }
        let r = self.so.wl.novo(Tipo::Resposta);
        self.so.wl.pedir(id, 3, &[U(r)])?;
        self.so.wl.pedir(id, 6, &[])?;
        self.superficies[i].parte.espera = Some(r);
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
                self.monitores.retain(|m| m.parte.nome != nome);
            }
            (Tipo::Resposta, 0) => {
                for s in &mut self.superficies {
                    if s.parte.espera == Some(e.de) {
                        s.parte.espera = None;
                    }
                }
                if let Some(i) = self.so.teclas_indo.iter().position(|t| t.0 == e.de) {
                    let (_, teclado) = self.so.teclas_indo.remove(i);
                    self.so.wl.pedir(teclado, 3, &[])?;
                }
            }
            (Tipo::Buffer, 0) => {
                for q in self.superficies.iter_mut().flat_map(|s| &mut s.parte.quadros) {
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
                    m.parte.giro = giro;
                }
            }
            (Tipo::Monitor, 3) => {
                let escala = e.i();
                if let Some(m) = self.monitores.iter_mut().find(|m| m.id == e.de) {
                    m.escala = escala.max(1) as u32 * 120;
                }
            }
            // Chegou depois de a superfície fechar: responder derrubaria a conexão.
            (Tipo::XdgSuperficie | Tipo::Camada, 0) if self.dona(e.de).is_none() => {}
            (Tipo::WmBase, 0) => {
                let n = e.u();
                self.so.wl.pedir(e.de, 3, &[U(n)])?;
            }
            (Tipo::XdgSuperficie, 0) => {
                let n = e.u();
                self.so.wl.pedir(e.de, 4, &[U(n)])?;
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
                self.so.wl.pedir(e.de, 6, &[U(n)])?;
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
        self.superficies.iter_mut().find(|s| s.parte.partes.iter().any(|p| p.0 == parte))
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
        let id = self.so.wl.novo(tipo);
        self.so.wl.pedir(registro, 0, &[U(nome), S(interface), U(versao), U(id)])?;
        match tipo {
            Tipo::Compositor => self.so.g.compositor = id,
            Tipo::Shm => self.so.g.shm = id,
            Tipo::Assento => self.so.g.assento = id,
            Tipo::WmBase => self.so.g.wm = id,
            Tipo::Camadas => self.so.g.camadas = id,
            Tipo::Copiador => (self.so.g.copiador, self.so.versao_copia) = (id, versao),
            Tipo::TecladosVirtuais => self.so.g.teclados = id,
            Tipo::Janelinhas => self.so.g.janelinhas = id,
            Tipo::Escalas => self.so.g.escalas = id,
            Tipo::Cursores => self.so.g.cursores = id,
            _ => self.monitores.push(Monitor {
                id, escala: 120, parte: ParteDoMonitor { nome, giro: 0 }, riscos: Riscos::default(),
            }),
        }
        Ok(())
    }

    /// Mouse e teclado podem chegar e sair a qualquer hora: o receptor do H100 é os dois.
    fn aparelhos_de_entrada(&mut self, tem: u32) -> io::Result<()> {
        let assento = self.so.g.assento;
        if tem & 1 != 0 && self.so.ponteiro == 0 {
            self.so.ponteiro = self.so.wl.novo(Tipo::Ponteiro);
            self.so.wl.pedir(assento, 0, &[U(self.so.ponteiro)])?;
        } else if tem & 1 == 0 && self.so.ponteiro != 0 {
            if self.so.cursor != 0 {
                self.so.wl.pedir(self.so.cursor, 0, &[])?;
            }
            self.so.wl.pedir(self.so.ponteiro, 1, &[])?;
            (self.so.ponteiro, self.so.cursor, self.mouse_em) = (0, 0, 0);
        }
        if tem & 2 != 0 && self.so.teclado == 0 {
            self.so.teclado = self.so.wl.novo(Tipo::Teclado);
            self.so.wl.pedir(assento, 1, &[U(self.so.teclado)])?;
        } else if tem & 2 == 0 && self.so.teclado != 0 {
            self.so.wl.pedir(self.so.teclado, 0, &[])?;
            (self.so.teclado, self.janela_com_foco) = (0, false);
        }
        Ok(())
    }

    pub(super) fn por_cursor(&mut self, forma: Forma) -> io::Result<()> {
        let forma = match forma {
            Forma::Nenhuma => {
                return self.so.wl.pedir(self.so.ponteiro, 0, &[U(self.so.entrada), U(0), I(0), I(0)]);
            }
            Forma::Seta => 1,
            Forma::Mao => 4,
            Forma::Cruz => 8,
        };
        if self.so.cursor == 0 && self.so.g.cursores != 0 {
            self.so.cursor = self.so.wl.novo(Tipo::Cursor);
            self.so.wl.pedir(self.so.g.cursores, 1, &[U(self.so.cursor), U(self.so.ponteiro)])?;
        }
        if self.so.cursor != 0 {
            self.so.wl.pedir(self.so.cursor, 1, &[U(self.so.entrada), U(forma)])?;
        }
        Ok(())
    }

    fn mouse(&mut self, mut e: Evento) -> io::Result<()> {
        match e.codigo {
            0 => {
                self.so.entrada = e.u();
                self.mouse_entrou(e.u(), e.f(), e.f())?;
            }
            1 => {
                e.u();
                self.mouse_saiu(e.u());
            }
            2 => {
                e.u();
                self.mouse_andou(e.f(), e.f())?;
            }
            3 => {
                let (serie, _, botao, apertou) = (e.u(), e.u(), e.u(), e.u() == 1);
                let botao = match botao {
                    272 => BotaoDoMouse::Esquerdo,
                    273 => BotaoDoMouse::Direito,
                    274 => BotaoDoMouse::Meio,
                    _ => BotaoDoMouse::Outro,
                };
                if self.clique(botao, apertou) {
                    let top = self.janela_aberta().map_or(0, |s| s.parte.partes[0].0);
                    self.so.wl.pedir(top, 5, &[U(self.so.g.assento), U(serie)])?;
                }
            }
            4 => {
                let (_, eixo, quanto) = (e.u(), e.u(), e.f());
                if eixo == 0 {
                    self.rolou(quanto * 3.0);
                }
            }
            _ => {}
        }
        Ok(())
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
                    self.teclou(codigo);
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

/// Toca o som, se o sistema tiver um tocador.
pub fn tocar(wav: Vec<u8>) {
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
