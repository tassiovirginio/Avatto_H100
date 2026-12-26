//! A parte do Windows.

use super::*;
use crate::win::*;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::Mutex;

/// Janelas pelo identificador do Windows; monitores, por um número nosso.
pub type Id = usize;

const OCULTA: &str = "H100ApresentadorOculta";
const JANELA: &str = "H100Apresentador";
const EFEITOS: &str = "H100ApresentadorEfeitos";
const TITULO: &str = "Apresentador H100";
/// Marca os nossos pedidos entre os que outro programa poderia mandar.
const NOSSO: usize = 0x4831_3030;
const DA_BANDEJA: u32 = 0x8001;

const PINTAR: u32 = 0x0F;
const FECHAR: u32 = 0x10;
const FIM_DA_SESSAO: u32 = 0x16;
const GANHOU_FOCO: u32 = 0x07;
const PERDEU_FOCO: u32 = 0x08;
const AJUSTES_MUDARAM: u32 = 0x1A;
const DADOS: u32 = 0x4A;
const TELA_MUDOU: u32 = 0x7E;
const TECLA_DESCEU: u32 = 0x100;
const MEXEU: u32 = 0x200;
const RODA: u32 = 0x20A;
const PERDEU_O_MOUSE: u32 = 0x215;
const SAIU: u32 = 0x2A3;
const ESCALA_MUDOU: u32 = 0x2E0;

const SEM_FOCO: u32 = 0x0800_0000;
const EM_CAMADA: u32 = 0x0008_0000;
const POR_CIMA: u32 = 8;
const FERRAMENTA: u32 = 0x80;
const DEIXA_PASSAR: u32 = 0x20;
const ESTILO_EXTRA: i32 = -20;
const SEM_MUDAR_LUGAR: u32 = 1 | 2;
const SEM_MUDAR_TAMANHO: u32 = 1;
const SEM_MUDAR_ORDEM: u32 = 4;
const SEM_ATIVAR: u32 = 0x10;

pub struct Sistema {
    oculta: H,
    /// Onde o ponteiro pegou a janela, a partir do canto dela.
    arrasto: Option<Lugar>,
    monitores_feitos: Id,
    /// Só um programa por pessoa. Fechar isto deixa outro abrir.
    _unico: Dono,
}

/// O que cada superfície tem no Windows.
pub struct Parte {
    dib: Option<Dib>,
    /// O que está desenhado nela.
    tem: Option<Desenhado>,
    /// Lugar na tela e medidas, em pontos.
    lugar: Retangulo,
    aparece: bool,
}

impl Parte {
    pub fn esperando(&self) -> bool {
        false
    }

    /// O que está desenhado não vale mais.
    pub fn refazer(&mut self) {
        self.tem = None;
    }
}

pub struct ParteDoMonitor {
    lugar: Retangulo,
    util: Retangulo,
}

enum Evento {
    Mensagem(H, u32, usize, isize),
    Pedido(String),
}

thread_local! {
    /// O que o Windows contou e ainda não foi atendido.
    static FILA: RefCell<VecDeque<Evento>> = const { RefCell::new(VecDeque::new()) };
    static CURSOR: Cell<H> = const { Cell::new(0) };
    /// A janela, a imagem dela e as medidas.
    static NA_JANELA: Cell<(H, H, i32, i32)> = const { Cell::new((0, 0, 0, 0)) };
}

fn guardar(e: Evento) {
    FILA.with(|f| f.borrow_mut().push_back(e));
}

/// Só anota o que aconteceu: quem atende é o laço, sem estar no meio de outra coisa.
unsafe extern "system" fn mensagem(h: H, m: u32, w: usize, l: isize) -> isize {
    const APAGAR: u32 = 0x14;
    const CURSOR_AQUI: u32 = 0x20;
    const PODE_ATIVAR: u32 = 0x21;
    const PODE_SAIR: u32 = 0x11;
    const COMANDO: u32 = 0x112;
    const MENU_PELO_TECLADO: usize = 0xF100;
    unsafe {
        match m {
            PINTAR if NA_JANELA.get().0 == h => {
                let (_, de, w, a) = NA_JANELA.get();
                let mut p = Pintura::default();
                let dc = BeginPaint(h, &mut p);
                BitBlt(dc, 0, 0, w, a, de, 0, 0, 0x00CC_0020);
                EndPaint(h, &p);
                0
            }
            APAGAR | PODE_SAIR => 1,
            CURSOR_AQUI if l & 0xFFFF == 1 => {
                SetCursor(CURSOR.get());
                1
            }
            PODE_ATIVAR if GetWindowLongPtrW(h, ESTILO_EXTRA) & SEM_FOCO as isize != 0 => 3,
            // Alt sozinho abriria um menu que não existe e pararia o laço.
            COMANDO if w & 0xFFF0 == MENU_PELO_TECLADO && l != 32 => 0,
            DADOS => {
                let c = &*(l as *const Copiado);
                if c.tipo != NOSSO || c.dados.is_null() || c.tamanho > 200 {
                    return 0;
                }
                let b = std::slice::from_raw_parts(c.dados, c.tamanho as usize);
                guardar(Evento::Pedido(String::from_utf8_lossy(b).into()));
                1
            }
            ESCALA_MUDOU => {
                if NA_JANELA.get().0 == h {
                    let r = &*(l as *const Retangulo);
                    SetWindowPos(h, 0, r.x0, r.y0, r.x1 - r.x0, r.y1 - r.y0, SEM_MUDAR_ORDEM | SEM_ATIVAR);
                }
                guardar(Evento::Mensagem(h, m, w, l));
                0
            }
            FECHAR | DA_BANDEJA | TECLA_DESCEU | MEXEU..=0x20D | PERDEU_O_MOUSE | SAIU => {
                guardar(Evento::Mensagem(h, m, w, l));
                0
            }
            FIM_DA_SESSAO | GANHOU_FOCO | PERDEU_FOCO | AJUSTES_MUDARAM | TELA_MUDOU => {
                guardar(Evento::Mensagem(h, m, w, l));
                DefWindowProcW(h, m, w, l)
            }
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}

/// Passa o pedido para o programa já aberto. Falso se não houver um.
pub fn avisar_aberto(p: &Pedido) -> bool {
    const DESISTE_SE_TRAVADO: u32 = 2;
    let classe = largo(OCULTA);
    let linha = p.em_linha();
    let c = Copiado { tipo: NOSSO, tamanho: linha.len() as u32, dados: linha.as_ptr() };
    unsafe {
        let h = FindWindowW(classe.as_ptr(), std::ptr::null());
        if h == 0 {
            return false;
        }
        let (mut processo, mut resposta) = (0, 0);
        GetWindowThreadProcessId(h, &mut processo);
        // Quem a pessoa acabou de abrir pode ceder a frente ao que já estava aberto.
        AllowSetForegroundWindow(processo);
        SendMessageTimeoutW(h, DADOS, 0, &c as *const _ as isize, DESISTE_SE_TRAVADO, 3000, &mut resposta) != 0
            && resposta == 1
    }
}

pub fn rodar(p: Pedido) -> io::Result<()> {
    const JA_TEM: i32 = 183;
    const POR_MONITOR: isize = -4;
    let nome = largo("Local\\h100-apresentador");
    for _ in 0..30 {
        if avisar_aberto(&p) || p.fazer.as_deref() == Some("encerrar") {
            return Ok(());
        }
        let unico = Dono(unsafe { CreateMutexW(0, 0, nome.as_ptr()) });
        if io::Error::last_os_error().raw_os_error() == Some(JA_TEM) {
            // O outro está abrindo ou fechando.
            drop(unico);
            std::thread::sleep(ms(100));
            continue;
        }
        unsafe { SetProcessDpiAwarenessContext(POR_MONITOR) };
        let mut app = App::novo(unico)?;
        app.atender(p);
        let fim = app.laco();
        app.fechar_janela();
        app.salvar_se_mudou()?;
        app.bandeja = None;
        unsafe { DestroyWindow(app.so.oculta) };
        return fim;
    }
    Err(io::Error::other("o aplicativo já está aberto, mas não responde"))
}

/// Os monitores ligados, com o principal na frente: lugar, área útil e escala em 120 avos.
fn monitores() -> Vec<(Retangulo, Retangulo, u32)> {
    unsafe extern "system" fn anotar(m: H, _: H, _: *const Retangulo, lista: isize) -> i32 {
        unsafe { &mut *(lista as *mut Vec<H>) }.push(m);
        1
    }
    let mut lista: Vec<H> = vec![];
    unsafe { EnumDisplayMonitors(0, 0, anotar, &mut lista as *mut _ as isize) };
    let mut achados: Vec<_> = lista.into_iter().filter_map(do_monitor).collect();
    achados.sort_by_key(|m| !m.3);
    achados.into_iter().map(|(r, util, escala, _)| (r, util, escala)).collect()
}

fn do_monitor(m: H) -> Option<(Retangulo, Retangulo, u32, bool)> {
    let mut d = DoMonitor { tamanho: size_of::<DoMonitor>() as u32, ..DoMonitor::default() };
    let (mut x, mut y) = (96, 96);
    unsafe {
        GetDpiForMonitor(m, 0, &mut x, &mut y);
        (GetMonitorInfoW(m, &mut d) != 0).then_some((d.tudo, d.util, em_120(x), d.principal & 1 != 0))
    }
}

fn em_120(pontos_por_polegada: u32) -> u32 {
    (pontos_por_polegada * 120 / 96).max(120)
}

fn ponteiro() -> Lugar {
    let mut p = Lugar::default();
    unsafe { GetCursorPos(&mut p) };
    p
}

fn medidas(r: &Retangulo) -> (i32, i32) {
    (r.x1 - r.x0, r.y1 - r.y0)
}

impl App {
    fn novo(unico: Dono) -> io::Result<Self> {
        const COM_SOMBRA: u32 = 0x0002_0000;
        let icone_do_programa = match unsafe { LoadIconW(GetModuleHandleW(std::ptr::null()), 1) } {
            0 => icone(32, &crate::bandeja::desenho(32, 0x1C63C4)),
            i => i,
        };
        registrar(OCULTA, 0, mensagem, 0)?;
        registrar(JANELA, COM_SOMBRA, mensagem, icone_do_programa)?;
        registrar(EFEITOS, 0, mensagem, icone_do_programa)?;
        let oculta = criar(FERRAMENTA, OCULTA, "h100-oculta", 0, Retangulo::default())?;
        let so = Sistema { oculta, arrasto: None, monitores_feitos: 0, _unico: unico };
        let mut app = App::com(so, Bandeja::abrir(oculta, DA_BANDEJA).ok());
        app.ver_monitores()?;
        Ok(app)
    }

    fn laco(&mut self) -> io::Result<()> {
        const TUDO: u32 = 0x04FF;
        const JA_CHEGADAS: u32 = 4;
        while !self.sair {
            self.volta()?;
            anotar_a_da_frente();
            // Sem um compositor que chame a cada quadro, o próprio laço marca o passo.
            let andando = self.onda_em.is_some() || self.monitores.iter().any(|m| !m.riscos.vivas.is_empty());
            let falta_pintar = self.superficies.iter().any(|s| s.pronta && s.suja);
            let folga = self.folga().max(0) as u32;
            let folga = if falta_pintar { 0 } else if andando { folga.min(10) } else { folga };
            let porta = self.porta.as_ref().map(|p| p.espera());
            let quantas = porta.is_some() as u32;
            unsafe { MsgWaitForMultipleObjectsEx(quantas, &porta.unwrap_or(0), folga, TUDO, JA_CHEGADAS) };
            self.ler_aparelho();
            let mut m = Mensagem::default();
            // O limite deixa a tela andar mesmo com o mouse sem parar.
            for _ in 0..200 {
                if unsafe { PeekMessageW(&mut m, 0, 0, 0, 1) } == 0 {
                    break;
                }
                unsafe { DispatchMessageW(&m) };
            }
            while let Some(e) = FILA.with(|f| f.borrow_mut().pop_front()) {
                self.evento(e)?;
            }
        }
        Ok(())
    }

    /// Guarda os monitores. Os que não mudaram continuam com os riscos.
    fn ver_monitores(&mut self) -> io::Result<()> {
        let achados = monitores();
        let iguais = achados.len() == self.monitores.len() && achados.iter().zip(&self.monitores)
            .all(|(a, m)| (a.0, a.1, a.2) == (m.parte.lugar, m.parte.util, m.escala));
        if iguais {
            return Ok(());
        }
        let mut velhos = std::mem::take(&mut self.monitores);
        for (lugar, util, escala) in achados {
            let parte = ParteDoMonitor { lugar, util };
            let velho = velhos.iter().position(|m| m.parte.lugar == lugar && m.escala == escala);
            let (id, riscos) = match velho.map(|i| velhos.remove(i)) {
                Some(m) => (m.id, m.riscos),
                None => {
                    self.so.monitores_feitos += 1;
                    (self.so.monitores_feitos, Riscos::default())
                }
            };
            self.monitores.push(Monitor { id, escala, parte, riscos });
        }
        // Os efeitos abrem de novo, nos lugares certos.
        self.largar_fotos()?;
        self.fechar_efeitos()?;
        (self.cena, self.caneta) = (None, None);
        Ok(())
    }

    pub(super) fn mostra_efeitos(&self) -> bool {
        true
    }

    /// O que este ambiente gráfico não deixa fazer.
    pub(super) fn faltas(&self) -> Vec<&'static str> {
        vec![]
    }

    pub(super) fn fotos_indo(&self) -> bool {
        false
    }

    pub(super) fn trazer_janela(&mut self) -> bool {
        const RESTAURAR: i32 = 9;
        let Some(h) = self.janela_aberta().map(|s| s.id) else { return false };
        unsafe {
            if IsIconic(h) != 0 {
                ShowWindow(h, RESTAURAR);
            }
            SetForegroundWindow(h);
        }
        true
    }

    pub(super) fn abrir_janela(&mut self) -> io::Result<()> {
        const NA_BARRA: u32 = 0x4_0000;
        const SOLTA_COM_MENU_E_MINIMIZAR: u32 = 0x8000_0000 | 0x8_0000 | 0x2_0000;
        const CANTOS: u32 = 33;
        const REDONDOS: u32 = 2;
        let achado = do_monitor(unsafe { MonitorFromPoint(ponteiro(), 2) });
        let Some((_, util, escala, _)) = achado else {
            return Err(io::Error::other("não achei nenhum monitor"));
        };
        let (cabe_w, cabe_h) = medidas(&util);
        let pontos = |n: i32| n * escala as i32 / 120;
        let (w, h) = (pontos(592).min(cabe_w), pontos(800).min(cabe_h - pontos(16)));
        let (x, y) = (util.x0 + (cabe_w - w) / 2, util.y0 + (cabe_h - h) / 2);
        let lugar = Retangulo { x0: x, y0: y, x1: x + w, y1: y + h };
        let id = criar(NA_BARRA, JANELA, TITULO, SOLTA_COM_MENU_E_MINIMIZAR, lugar)?;
        // O Windows 10 não tem cantos redondos e recusa, sem problema.
        unsafe { DwmSetWindowAttribute(id, CANTOS, &REDONDOS, 4) };
        NA_JANELA.set((id, 0, 0, 0));
        self.superficie(id, Papel::Janela, lugar, escala);
        Ok(())
    }

    pub(super) fn abrir_efeito(&mut self, monitor: Id, papel: Papel) -> io::Result<()> {
        let Some(m) = self.monitores.iter().find(|m| m.id == monitor) else { return Ok(()) };
        let (lugar, escala) = (m.parte.lugar, m.escala);
        let id = criar(EM_CAMADA | POR_CIMA | FERRAMENTA | SEM_FOCO, EFEITOS, "h100-efeitos", 0x8000_0000, lugar)?;
        self.superficie(id, papel, lugar, escala);
        Ok(())
    }

    pub(super) fn abrir_aviso(&mut self, papel: Papel) -> io::Result<()> {
        let Some(m) = self.monitores.first() else { return Ok(()) };
        let (util, escala) = (m.parte.util, m.escala);
        let pontos = |n: i32| n * escala as i32 / 120;
        let (x1, y0) = (util.x1 - pontos(16), util.y0 + pontos(16));
        let lugar = Retangulo { x0: x1 - pontos(360), y0, x1, y1: y0 + pontos(76) };
        let ex = EM_CAMADA | POR_CIMA | FERRAMENTA | SEM_FOCO | DEIXA_PASSAR;
        let id = criar(ex, EFEITOS, "h100-aviso", 0x8000_0000, lugar)?;
        self.superficie(id, papel, lugar, escala);
        Ok(())
    }

    fn superficie(&mut self, id: Id, papel: Papel, lugar: Retangulo, escala: u32) {
        let (w, h) = medidas(&lugar);
        let logico = |n: i32| (n * 120 + escala as i32 - 1) / escala as i32;
        self.superficies.push(Superficie {
            id, papel, w: logico(w), h: logico(h), escala, pronta: true, suja: true, mostrado: None,
            parte: Parte { dib: None, tem: None, lugar, aparece: false },
        });
    }

    pub(super) fn destruir(&mut self, id: Id) -> io::Result<()> {
        let Some(i) = self.superficies.iter().position(|s| s.id == id) else { return Ok(()) };
        if NA_JANELA.get().0 == id {
            NA_JANELA.set((0, 0, 0, 0));
            self.so.arrasto = None;
            // Os botões do passador têm de voltar a chegar nos slides.
            if unsafe { GetForegroundWindow() } == id {
                voltar_para_a_anterior();
            }
        }
        self.superficies.remove(i);
        unsafe { DestroyWindow(id) };
        if self.mouse_em == id {
            self.mouse_em = 0;
        }
        Ok(())
    }

    // Foto da tela, para a lupa, o desfoque e o borrão

    pub(super) fn fotografar(&mut self) -> io::Result<()> {
        const COPIAR_COM_CAMADAS: u32 = 0x00CC_0020 | 0x4000_0000;
        unsafe { DwmFlush() }; // o que acabou de fechar ainda pode estar na tela
        let fotos = self.monitores.iter().map(|m| {
            let (w, h) = medidas(&m.parte.lugar);
            let foto = Dib::nova(w as usize, h as usize).ok().and_then(|mut d| {
                let copiou = unsafe {
                    let tela = GetDC(0);
                    let r = BitBlt(d.dc, 0, 0, w, h, tela, m.parte.lugar.x0, m.parte.lugar.y0, COPIAR_COM_CAMADAS);
                    ReleaseDC(0, tela);
                    r != 0
                };
                copiou.then(|| Imagem {
                    w: d.w, h: d.h,
                    pontos: d.pontos().iter().map(|p| p | 0xFF00_0000).collect(),
                })
            });
            if foto.is_none() {
                eprintln!("h100: não consegui copiar a tela");
            }
            (m.id, foto)
        }).collect();
        self.mostrar_com(fotos)
    }

    pub(super) fn largar_fotos(&mut self) -> io::Result<()> {
        self.foto_em = None;
        Ok(())
    }

    // Teclas

    /// Devolve o foco à janela anterior. Diz quanto esperar por ela.
    pub(super) fn devolver_foco(&mut self) -> io::Result<Option<Duration>> {
        match voltar_para_a_anterior() {
            true => Ok(Some(ms(120))),
            false => Err(io::Error::other("abra a apresentação primeiro")),
        }
    }

    pub(super) fn enviar_tecla(&mut self, t: Tecla) -> io::Result<()> {
        const TECLADO: u32 = 1;
        const ESTENDIDA: u32 = 1;
        const SOLTOU: u32 = 2;
        let (tecla, codigo, modo) = match t {
            Tecla::Proximo => (0x22, 0x51, ESTENDIDA),
            Tecla::Anterior => (0x21, 0x49, ESTENDIDA),
            Tecla::Iniciar => (0x74, 0x3F, 0),
            Tecla::Sair => (0x1B, 0x01, 0),
        };
        let e = |modo| Entrada { tipo: TECLADO, tecla, codigo, modo, ..Entrada::default() };
        let duas = [e(modo), e(modo | SOLTOU)];
        if unsafe { SendInput(2, duas.as_ptr(), size_of::<Entrada>() as i32) } != 2 {
            self.recado("O Windows não deixou enviar a tecla");
        }
        Ok(())
    }

    // Desenho

    pub(super) fn pintar_uma(&mut self, i: usize) -> io::Result<()> {
        let s = &mut self.superficies[i];
        let (w, h) = medidas(&s.parte.lugar);
        let (w, h) = (w.max(1) as usize, h.max(1) as usize);
        let mut dib = match s.parte.dib.take().filter(|d| (d.w, d.h) == (w, h)) {
            Some(d) => d,
            None => {
                s.parte.tem = None;
                s.mostrado = None;
                Dib::nova(w, h)?
            }
        };
        let mut tem = s.parte.tem.take();
        let mudou = self.compor(i, dib.pontos(), (w, h), &mut tem);
        let s = &mut self.superficies[i];
        s.parte.tem = tem;
        if let Some((d, regiao)) = mudou {
            let r = Retangulo {
                x0: d.x.max(0.0) as i32, y0: d.y.max(0.0) as i32,
                x1: ((d.x + d.w).ceil() as i32 + 1).min(w as i32), y1: ((d.y + d.h).ceil() as i32 + 1).min(h as i32),
            };
            if r.x1 > r.x0 && r.y1 > r.y0 {
                if let Papel::Janela = s.papel {
                    mostrar_janela(s, &dib, r);
                } else if let Err(e) = mostrar_camada(s, &mut dib, r) {
                    // Com a tela bloqueada, por exemplo, o Windows recusa. A próxima vez acerta.
                    eprintln!("h100: não consegui mostrar o efeito: {e}");
                    (s.mostrado, s.parte.tem, s.parte.dib) = (None, None, Some(dib));
                    return Ok(());
                }
            }
            let (id, primeira) = (s.id, !s.parte.aparece);
            s.parte.aparece = true;
            s.parte.dib = Some(dib);
            if matches!(s.papel, Papel::Efeito { .. }) {
                self.acertar_o_mouse(id, primeira, regiao)?;
            }
        } else {
            s.parte.dib = Some(dib);
        }
        Ok(())
    }

    /// O Windows só conta do ponteiro quando ele se mexe, e a superfície abre debaixo dele.
    fn acertar_o_mouse(&mut self, id: Id, primeira: bool, regiao: Option<bool>) -> io::Result<()> {
        let Some(s) = self.superficies.iter().find(|s| s.id == id) else { return Ok(()) };
        let Papel::Efeito { passa, .. } = s.papel else { return Ok(()) };
        if passa {
            if regiao == Some(true) && self.mouse_em == id {
                self.mouse_saiu(id);
            }
            return Ok(());
        }
        if !primeira && regiao != Some(false) || self.mouse_em == id {
            return Ok(());
        }
        let (p, r, escala) = (ponteiro(), s.parte.lugar, s.escala as f32 / 120.0);
        if p.x < r.x0 || p.x >= r.x1 || p.y < r.y0 || p.y >= r.y1 {
            return Ok(());
        }
        self.entrou(id, (p.x - r.x0) as f32 / escala, (p.y - r.y0) as f32 / escala)
    }

    fn entrou(&mut self, id: Id, x: f32, y: f32) -> io::Result<()> {
        const AVISAR_SAIDA: u32 = 2;
        if self.mouse_em != 0 {
            self.mouse_saiu(self.mouse_em);
        }
        let mut t = AcharSaida { tamanho: size_of::<AcharSaida>() as u32, modo: AVISAR_SAIDA, janela: id, hora: 0 };
        unsafe { TrackMouseEvent(&mut t) };
        self.mouse_entrou(id, x, y)
    }

    pub(super) fn por_cursor(&mut self, forma: Forma) -> io::Result<()> {
        let nome = match forma {
            Forma::Nenhuma => 0,
            Forma::Seta => 32512,
            Forma::Mao => 32649,
            Forma::Cruz => 32515,
        };
        let c = if nome == 0 { 0 } else { unsafe { LoadCursorW(0, nome) } };
        CURSOR.set(c);
        unsafe { SetCursor(c) };
        Ok(())
    }

    // Mensagens do Windows

    fn evento(&mut self, e: Evento) -> io::Result<()> {
        let (h, m, w, l) = match e {
            Evento::Mensagem(h, m, w, l) => (h, m, w, l),
            Evento::Pedido(linha) => {
                let args: Vec<_> = linha.split_whitespace().collect();
                if let Some(p) = Pedido::ler(&args) {
                    self.atender(p);
                }
                return Ok(());
            }
        };
        match m {
            DA_BANDEJA => self.ler_bandeja(),
            FIM_DA_SESSAO => self.sair |= w != 0,
            TELA_MUDOU | AJUSTES_MUDARAM => self.ver_monitores()?,
            ESCALA_MUDOU => {
                self.ver_monitores()?;
                self.nova_escala(h, em_120(w as u32 & 0xFFFF));
            }
            // Já fechou.
            _ if !self.superficies.iter().any(|s| s.id == h) => {}
            FECHAR => self.fechar_janela(),
            GANHOU_FOCO | PERDEU_FOCO if NA_JANELA.get().0 == h => {
                self.janela_com_foco = m == GANHOU_FOCO;
                self.shift = false;
            }
            TECLA_DESCEU => self.tecla_desceu(w, l),
            RODA => self.rolou((w >> 16) as i16 as f32 / -120.0 * 45.0),
            SAIU => {
                if self.mouse_em == h {
                    self.mouse_saiu(h);
                }
            }
            PERDEU_O_MOUSE => self.so.arrasto = None,
            MEXEU..=0x20D => self.mouse(h, m, w, l)?,
            _ => {}
        }
        Ok(())
    }

    fn nova_escala(&mut self, id: Id, escala: u32) {
        let Some(s) = self.superficies.iter_mut().find(|s| s.id == id) else { return };
        if !matches!(s.papel, Papel::Janela) {
            return;
        }
        let mut r = Retangulo::default();
        unsafe { GetWindowRect(id, &mut r) };
        (s.parte.lugar, s.escala, s.suja) = (r, escala, true);
        let (w, h) = medidas(&r);
        (s.w, s.h) = (w * 120 / escala as i32, h * 120 / escala as i32);
        if self.so.arrasto.is_some() {
            let p = ponteiro();
            self.so.arrasto = Some(Lugar { x: p.x - r.x0, y: p.y - r.y0 });
        }
    }

    fn tecla_desceu(&mut self, tecla: usize, l: isize) {
        const SHIFT: i32 = 0x10;
        const REPETIDA: isize = 1 << 30;
        self.shift = unsafe { GetKeyState(SHIFT) } < 0;
        let codigo = match tecla {
            0x09 => 15,
            0x0D => 28,
            0x20 => 57,
            0x25 => 105,
            0x26 => 103,
            0x27 => 106,
            0x28 => 108,
            _ => return,
        };
        if self.janela_com_foco && !(matches!(codigo, 28 | 57) && l & REPETIDA != 0) {
            self.teclou(codigo);
        }
    }

    fn mouse(&mut self, h: Id, m: u32, w: usize, l: isize) -> io::Result<()> {
        if let (Some(a), MEXEU) = (self.so.arrasto, m) {
            let p = ponteiro();
            unsafe { SetWindowPos(h, 0, p.x - a.x, p.y - a.y, 0, 0, SEM_MUDAR_TAMANHO | SEM_MUDAR_ORDEM | SEM_ATIVAR) };
            return Ok(());
        }
        let escala = self.superficies.iter().find(|s| s.id == h).map_or(120, |s| s.escala) as f32 / 120.0;
        let (x, y) = (l as i16 as f32 / escala, (l >> 16) as i16 as f32 / escala);
        if self.mouse_em == h { self.mouse_andou(x, y)? } else { self.entrou(h, x, y)? }
        let (botao, apertou) = match m {
            0x201 | 0x203 => (BotaoDoMouse::Esquerdo, true),
            0x202 => (BotaoDoMouse::Esquerdo, false),
            0x204 | 0x206 => (BotaoDoMouse::Direito, true),
            0x205 => (BotaoDoMouse::Direito, false),
            0x207 | 0x209 => (BotaoDoMouse::Meio, true),
            0x208 => (BotaoDoMouse::Meio, false),
            0x20B | 0x20D => (BotaoDoMouse::Outro, true),
            0x20C => (BotaoDoMouse::Outro, false),
            _ => return Ok(()),
        };
        // Com um botão apertado, o ponteiro é nosso mesmo fora da superfície.
        if apertou {
            unsafe { SetCapture(h) };
        } else if w & 0x73 == 0 {
            unsafe { ReleaseCapture() };
        }
        if self.clique(botao, apertou) {
            // Do lugar do clique, não de onde o ponteiro já está agora. A janela não tem moldura.
            self.so.arrasto = Some(Lugar { x: l as i16 as i32, y: (l >> 16) as i16 as i32 });
        }
        Ok(())
    }
}

fn mostrar_janela(s: &Superficie, d: &Dib, r: Retangulo) {
    const MOSTRAR: i32 = 5;
    NA_JANELA.set((s.id, d.dc, d.w as i32, d.h as i32));
    unsafe {
        if s.parte.aparece {
            InvalidateRect(s.id, &r, 0);
            UpdateWindow(s.id);
        } else {
            ShowWindow(s.id, MOSTRAR);
            SetForegroundWindow(s.id);
        }
    }
}

fn mostrar_camada(s: &Superficie, d: &mut Dib, r: Retangulo) -> io::Result<()> {
    const COM_TRANSPARENCIA: u32 = 2;
    const POR_CIMA_DE_TODAS: H = usize::MAX;
    const MOSTRAR: u32 = 0x40;
    /// Preto quase invisível: um ponto vazio deixaria o clique passar.
    const QUASE_NADA: u32 = 0x0100_0000;
    let passa = matches!(s.papel, Papel::Aviso { .. } | Papel::Efeito { passa: true, .. });
    if !passa {
        let w = d.w;
        for linha in d.pontos().chunks_exact_mut(w).take(r.y1 as usize).skip(r.y0 as usize) {
            for p in &mut linha[r.x0 as usize..r.x1 as usize] {
                if *p >> 24 == 0 {
                    *p = QUASE_NADA;
                }
            }
        }
    }
    let canto = Lugar { x: s.parte.lugar.x0, y: s.parte.lugar.y0 };
    let medidas = Lugar { x: d.w as i32, y: d.h as i32 };
    let mistura = [0, 0, 255, 1];
    let c = Camada {
        tamanho: size_of::<Camada>() as u32, dc_destino: 0, destino: &canto, medidas: &medidas, dc: d.dc,
        origem: &Lugar::default(), cor: 0, mistura: &mistura, modo: COM_TRANSPARENCIA,
        mudou: if s.parte.aparece { &r } else { std::ptr::null() },
    };
    unsafe {
        if matches!(s.papel, Papel::Efeito { .. }) {
            let antes = GetWindowLongPtrW(s.id, ESTILO_EXTRA);
            let agora = if passa { antes | DEIXA_PASSAR as isize } else { antes & !(DEIXA_PASSAR as isize) };
            if agora != antes {
                SetWindowLongPtrW(s.id, ESTILO_EXTRA, agora);
            }
        }
        if UpdateLayeredWindowIndirect(s.id, &c) == 0 {
            return Err(io::Error::last_os_error());
        }
        if !s.parte.aparece {
            SetWindowPos(s.id, POR_CIMA_DE_TODAS, 0, 0, 0, 0, SEM_MUDAR_LUGAR | SEM_ATIVAR | MOSTRAR);
        }
    }
    Ok(())
}

/// Toca o som sem esperar o fim.
pub fn tocar(wav: Vec<u8>) {
    const DA_MEMORIA_SEM_ESPERAR: u32 = 4 | 1 | 2;
    /// O Windows lê daqui enquanto toca.
    static TOCANDO: Mutex<Vec<u8>> = Mutex::new(vec![]);
    let mut som = TOCANDO.lock().unwrap();
    unsafe {
        PlaySoundW(std::ptr::null(), 0, 0);
        *som = wav;
        PlaySoundW(som.as_ptr(), 0, DA_MEMORIA_SEM_ESPERAR);
    }
}
