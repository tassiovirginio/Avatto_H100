//! As funções do Windows que usamos, declaradas à mão, e alguns cuidados em volta delas.

use std::ffi::OsStr;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Um identificador do Windows. Zero: nenhum.
pub type H = usize;
pub type Janelar = unsafe extern "system" fn(H, u32, usize, isize) -> isize;

pub const INVALIDO: H = usize::MAX;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lugar {
    pub x: i32,
    pub y: i32,
}

/// Esquerda, topo, direita e pé.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Retangulo {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Guid(pub u32, pub u16, pub u16, pub [u8; 8]);

#[repr(C)]
#[derive(Default)]
pub struct Sobreposto {
    pub internos: [usize; 2],
    pub posicao: u64,
    pub evento: H,
}

#[repr(C)]
#[derive(Default)]
pub struct Mensagem {
    pub janela: H,
    pub codigo: u32,
    pub w: usize,
    pub l: isize,
    pub hora: u32,
    pub lugar: Lugar,
    pub particular: u32,
}

#[repr(C)]
pub struct Classe {
    pub tamanho: u32,
    pub estilo: u32,
    pub funcao: Janelar,
    pub extras: [i32; 2],
    pub programa: H,
    pub icone: H,
    pub cursor: H,
    pub fundo: H,
    pub menu: *const u16,
    pub nome: *const u16,
    pub icone_pequeno: H,
}

#[repr(C)]
#[derive(Default)]
pub struct Pintura {
    pub dc: H,
    pub apagar: i32,
    pub r: Retangulo,
    pub resto: [i32; 2],
    pub reservado: [u8; 32],
}

#[repr(C)]
#[derive(Default)]
pub struct DoMonitor {
    pub tamanho: u32,
    pub tudo: Retangulo,
    pub util: Retangulo,
    pub principal: u32,
}

/// Um evento de teclado para o SendInput.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Entrada {
    pub tipo: u32,
    pub _a: u32,
    pub tecla: u16,
    pub codigo: u16,
    pub modo: u32,
    pub hora: u32,
    pub _b: u32,
    pub extra: usize,
    pub _c: usize,
}

#[repr(C)]
pub struct Camada {
    pub tamanho: u32,
    pub dc_destino: H,
    pub destino: *const Lugar,
    pub medidas: *const Lugar,
    pub dc: H,
    pub origem: *const Lugar,
    pub cor: u32,
    pub mistura: *const [u8; 4],
    pub modo: u32,
    pub mudou: *const Retangulo,
}

#[repr(C)]
#[derive(Default)]
pub struct Bitmap {
    pub tamanho: u32,
    pub w: i32,
    pub h: i32,
    pub planos: u16,
    pub bits: u16,
    pub resto: [u32; 6],
    pub cores: u32,
}

#[repr(C)]
pub struct DadosDoIcone {
    pub tamanho: u32,
    pub janela: H,
    pub numero: u32,
    pub tem: u32,
    pub aviso: u32,
    pub icone: H,
    pub dica: [u16; 128],
    pub estado: [u32; 2],
    pub texto: [u16; 256],
    pub versao: u32,
    pub titulo: [u16; 64],
    pub modo: u32,
    pub guid: Guid,
    pub balao: H,
}

#[repr(C)]
pub struct Icone {
    pub e_icone: i32,
    pub x: u32,
    pub y: u32,
    pub mascara: H,
    pub cor: H,
}

#[repr(C)]
pub struct Copiado {
    pub tipo: usize,
    pub tamanho: u32,
    pub dados: *const u8,
}

#[repr(C)]
#[derive(Default)]
pub struct AcharSaida {
    pub tamanho: u32,
    pub modo: u32,
    pub janela: H,
    pub hora: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct Interface {
    pub tamanho: u32,
    pub guid: Guid,
    pub modo: u32,
    pub reservado: usize,
}

#[repr(C)]
#[derive(Default)]
pub struct Atributos {
    pub tamanho: u32,
    pub fabricante: u16,
    pub produto: u16,
    pub versao: u16,
}

#[repr(C)]
#[derive(Default)]
pub struct Capacidades {
    pub uso: u16,
    pub pagina: u16,
    pub entrada: u16,
    pub saida: u16,
    pub ajuste: u16,
    pub reservado: [u16; 17],
    pub nos: u16,
    pub da_entrada: [u16; 3],
    /// Botões, valores e índices da saída.
    pub da_saida: [u16; 3],
    pub do_ajuste: [u16; 3],
}

/// Só o que lemos de HIDP_VALUE_CAPS.
#[repr(C, align(4))]
#[derive(Clone, Copy)]
pub struct Valor {
    pub pagina: u16,
    pub relatorio: u8,
    pub resto: [u8; 69],
}

// Os tamanhos dos cabeçalhos do Windows de 64 bits.
macro_rules! medir {
    ($($t:ty = $n:literal),+ $(,)?) => { $(const _: () = assert!(size_of::<$t>() == $n);)+ };
}
medir!(
    Sobreposto = 32, Mensagem = 48, Classe = 80, Pintura = 72, DoMonitor = 40, Entrada = 40,
    Camada = 80, Bitmap = 44, DadosDoIcone = 976, Icone = 32, Copiado = 24, AcharSaida = 24,
    Interface = 32, Atributos = 12, Capacidades = 64, Valor = 72, Guid = 16,
);

#[link(name = "kernel32")]
extern "system" {
    pub fn CloseHandle(h: H) -> i32;
    pub fn CreateFileW(nome: *const u16, acesso: u32, dividir: u32, seg: H, como: u32, modo: u32, modelo: H) -> H;
    pub fn ReadFile(h: H, b: *mut u8, n: u32, lidos: *mut u32, o: *mut Sobreposto) -> i32;
    pub fn WriteFile(h: H, b: *const u8, n: u32, escritos: *mut u32, o: *mut Sobreposto) -> i32;
    pub fn GetOverlappedResult(h: H, o: *mut Sobreposto, n: *mut u32, esperar: i32) -> i32;
    pub fn CancelIoEx(h: H, o: *mut Sobreposto) -> i32;
    pub fn CreateEventW(seg: H, manual: i32, ligado: i32, nome: *const u16) -> H;
    pub fn WaitForSingleObject(h: H, ms: u32) -> u32;
    pub fn CreateNamedPipeW(nome: *const u16, abrir: u32, modo: u32, max: u32, saida: u32, entrada: u32, espera: u32, seg: H) -> H;
    pub fn PeekNamedPipe(h: H, b: *mut u8, n: u32, lidos: *mut u32, total: *mut u32, resta: *mut u32) -> i32;
    pub fn SetNamedPipeHandleState(h: H, modo: *const u32, a: H, b: H) -> i32;
    pub fn CreateMutexW(seg: H, dono: i32, nome: *const u16) -> H;
    pub fn GetModuleHandleW(nome: *const u16) -> H;
    pub fn GetCurrentProcessId() -> u32;
    pub fn AttachConsole(processo: u32) -> i32;
    pub fn GetStdHandle(qual: u32) -> H;
}

#[link(name = "user32")]
extern "system" {
    pub fn RegisterClassExW(c: *const Classe) -> u16;
    pub fn CreateWindowExW(ex: u32, classe: *const u16, nome: *const u16, estilo: u32, x: i32, y: i32, w: i32, h: i32, mae: H, menu: H, prog: H, p: H) -> H;
    pub fn DestroyWindow(h: H) -> i32;
    pub fn DefWindowProcW(h: H, m: u32, w: usize, l: isize) -> isize;
    pub fn PeekMessageW(m: *mut Mensagem, h: H, a: u32, b: u32, tirar: u32) -> i32;
    pub fn GetMessageW(m: *mut Mensagem, h: H, a: u32, b: u32) -> i32;
    pub fn DispatchMessageW(m: *const Mensagem) -> isize;
    pub fn PostMessageW(h: H, m: u32, w: usize, l: isize) -> i32;
    pub fn SendMessageTimeoutW(h: H, m: u32, w: usize, l: isize, modo: u32, ms: u32, r: *mut usize) -> isize;
    pub fn PostQuitMessage(codigo: i32);
    pub fn MsgWaitForMultipleObjectsEx(n: u32, hs: *const H, ms: u32, quais: u32, modo: u32) -> u32;
    pub fn ShowWindow(h: H, como: i32) -> i32;
    pub fn SetWindowPos(h: H, depois: H, x: i32, y: i32, w: i32, a: i32, modo: u32) -> i32;
    pub fn GetWindowRect(h: H, r: *mut Retangulo) -> i32;
    pub fn GetWindowLongPtrW(h: H, qual: i32) -> isize;
    pub fn SetWindowLongPtrW(h: H, qual: i32, v: isize) -> isize;
    pub fn SetForegroundWindow(h: H) -> i32;
    pub fn GetForegroundWindow() -> H;
    pub fn AllowSetForegroundWindow(processo: u32) -> i32;
    pub fn FindWindowW(classe: *const u16, nome: *const u16) -> H;
    pub fn GetTopWindow(h: H) -> H;
    pub fn GetWindow(h: H, qual: u32) -> H;
    pub fn GetWindowThreadProcessId(h: H, processo: *mut u32) -> u32;
    pub fn GetWindowTextLengthW(h: H) -> i32;
    pub fn GetClassNameW(h: H, b: *mut u16, n: i32) -> i32;
    pub fn IsWindow(h: H) -> i32;
    pub fn IsWindowVisible(h: H) -> i32;
    pub fn IsIconic(h: H) -> i32;
    pub fn InvalidateRect(h: H, r: *const Retangulo, apagar: i32) -> i32;
    pub fn UpdateWindow(h: H) -> i32;
    pub fn BeginPaint(h: H, p: *mut Pintura) -> H;
    pub fn EndPaint(h: H, p: *const Pintura) -> i32;
    pub fn GetDC(h: H) -> H;
    pub fn ReleaseDC(h: H, dc: H) -> i32;
    pub fn UpdateLayeredWindowIndirect(h: H, c: *const Camada) -> i32;
    pub fn SetCursor(c: H) -> H;
    pub fn LoadCursorW(prog: H, nome: usize) -> H;
    pub fn LoadIconW(prog: H, nome: usize) -> H;
    pub fn GetCursorPos(p: *mut Lugar) -> i32;
    pub fn SetCapture(h: H) -> H;
    pub fn ReleaseCapture() -> i32;
    pub fn TrackMouseEvent(t: *mut AcharSaida) -> i32;
    pub fn GetKeyState(tecla: i32) -> i16;
    pub fn SendInput(n: u32, e: *const Entrada, tamanho: i32) -> u32;
    pub fn EnumDisplayMonitors(dc: H, r: H, f: unsafe extern "system" fn(H, H, *const Retangulo, isize) -> i32, p: isize) -> i32;
    pub fn GetMonitorInfoW(m: H, d: *mut DoMonitor) -> i32;
    pub fn MonitorFromPoint(p: Lugar, modo: u32) -> H;
    pub fn SetProcessDpiAwarenessContext(c: isize) -> i32;
    pub fn GetSystemMetrics(qual: i32) -> i32;
    pub fn RegisterWindowMessageW(nome: *const u16) -> u32;
    pub fn SetTimer(h: H, n: usize, ms: u32, f: H) -> usize;
    pub fn KillTimer(h: H, n: usize) -> i32;
    pub fn CreatePopupMenu() -> H;
    pub fn AppendMenuW(m: H, modo: u32, n: usize, texto: *const u16) -> i32;
    pub fn TrackPopupMenuEx(m: H, modo: u32, x: i32, y: i32, h: H, p: H) -> i32;
    pub fn EndMenu() -> i32;
    pub fn DestroyMenu(m: H) -> i32;
    pub fn CreateIconIndirect(i: *const Icone) -> H;
    pub fn DestroyIcon(i: H) -> i32;
    pub fn MessageBoxW(h: H, texto: *const u16, titulo: *const u16, modo: u32) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    pub fn CreateCompatibleDC(dc: H) -> H;
    pub fn DeleteDC(dc: H) -> i32;
    pub fn CreateDIBSection(dc: H, b: *const Bitmap, uso: u32, pontos: *mut *mut u32, s: H, n: u32) -> H;
    pub fn CreateBitmap(w: i32, h: i32, planos: u32, bits: u32, dados: *const u8) -> H;
    pub fn SelectObject(dc: H, o: H) -> H;
    pub fn DeleteObject(o: H) -> i32;
    pub fn BitBlt(dc: H, x: i32, y: i32, w: i32, h: i32, de: H, dx: i32, dy: i32, como: u32) -> i32;
    pub fn GdiFlush() -> i32;
}

#[link(name = "shell32")]
extern "system" {
    pub fn Shell_NotifyIconW(o_que: u32, d: *const DadosDoIcone) -> i32;
}

#[link(name = "shcore")]
extern "system" {
    pub fn GetDpiForMonitor(m: H, tipo: u32, x: *mut u32, y: *mut u32) -> i32;
}

#[link(name = "dwmapi")]
extern "system" {
    pub fn DwmFlush() -> i32;
    pub fn DwmSetWindowAttribute(h: H, qual: u32, v: *const u32, n: u32) -> i32;
    pub fn DwmGetWindowAttribute(h: H, qual: u32, v: *mut u32, n: u32) -> i32;
}

#[link(name = "winmm")]
extern "system" {
    pub fn PlaySoundW(som: *const u8, prog: H, modo: u32) -> i32;
}

#[link(name = "advapi32")]
extern "system" {
    pub fn RegCreateKeyExW(raiz: isize, nome: *const u16, r: u32, classe: H, modo: u32, acesso: u32, seg: H, chave: *mut H, novo: H) -> i32;
    pub fn RegOpenKeyExW(raiz: isize, nome: *const u16, modo: u32, acesso: u32, chave: *mut H) -> i32;
    pub fn RegQueryValueExW(chave: H, nome: *const u16, r: H, tipo: *mut u32, b: *mut u8, n: *mut u32) -> i32;
    pub fn RegSetValueExW(chave: H, nome: *const u16, r: u32, tipo: u32, b: *const u8, n: u32) -> i32;
    pub fn RegDeleteValueW(chave: H, nome: *const u16) -> i32;
    pub fn RegCloseKey(chave: H) -> i32;
}

#[link(name = "setupapi")]
extern "system" {
    pub fn SetupDiGetClassDevsW(g: *const Guid, e: H, h: H, modo: u32) -> H;
    pub fn SetupDiEnumDeviceInterfaces(l: H, d: H, g: *const Guid, n: u32, i: *mut Interface) -> i32;
    pub fn SetupDiGetDeviceInterfaceDetailW(l: H, i: *const Interface, d: *mut u32, n: u32, precisa: *mut u32, i2: H) -> i32;
    pub fn SetupDiDestroyDeviceInfoList(l: H) -> i32;
}

#[link(name = "hid")]
extern "system" {
    pub fn HidD_GetHidGuid(g: *mut Guid);
    pub fn HidD_GetAttributes(h: H, a: *mut Atributos) -> u8;
    pub fn HidD_GetPreparsedData(h: H, p: *mut H) -> u8;
    pub fn HidD_FreePreparsedData(p: H) -> u8;
    pub fn HidP_GetCaps(p: H, c: *mut Capacidades) -> i32;
    pub fn HidP_GetValueCaps(tipo: u32, v: *mut Valor, n: *mut u16, p: H) -> i32;
}

/// O texto como o Windows espera, com o zero no fim.
pub fn largo(t: impl AsRef<OsStr>) -> Vec<u16> {
    t.as_ref().encode_wide().chain([0]).collect()
}

/// Um identificador, ou o erro que o Windows deu no lugar dele.
pub fn certo(h: H) -> io::Result<H> {
    if h == 0 || h == INVALIDO { Err(io::Error::last_os_error()) } else { Ok(h) }
}

/// Um identificador que se fecha sozinho.
pub struct Dono(pub H);

impl Drop for Dono {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

/// Uma imagem que o Windows e nós enxergamos.
pub struct Dib {
    pub dc: H,
    imagem: H,
    antiga: H,
    pontos: *mut u32,
    pub w: usize,
    pub h: usize,
}

impl Dib {
    pub fn nova(w: usize, h: usize) -> io::Result<Self> {
        let b = Bitmap { tamanho: 40, w: w as i32, h: -(h as i32), planos: 1, bits: 32, ..Bitmap::default() };
        let mut pontos = std::ptr::null_mut();
        unsafe {
            let imagem = certo(CreateDIBSection(0, &b, 0, &mut pontos, 0, 0))?;
            let dc = CreateCompatibleDC(0);
            if dc == 0 || pontos.is_null() {
                DeleteObject(imagem);
                return Err(io::Error::other("o Windows não deu memória para a imagem"));
            }
            Ok(Dib { dc, imagem, antiga: SelectObject(dc, imagem), pontos, w, h })
        }
    }

    pub fn pontos(&mut self) -> &mut [u32] {
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.pontos, self.w * self.h)
        }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.antiga);
            DeleteDC(self.dc);
            DeleteObject(self.imagem);
        }
    }
}

/// Um ícone de `n` por `n` pontos.
pub fn icone(n: usize, pontos: &[u32]) -> H {
    let Ok(mut d) = Dib::nova(n, n) else { return 0 };
    d.pontos().copy_from_slice(pontos);
    let vazia = vec![0u8; n.div_ceil(16) * 2 * n];
    unsafe {
        SelectObject(d.dc, d.antiga); // uma imagem em uso não serve para o ícone
        let mascara = CreateBitmap(n as i32, n as i32, 1, 1, vazia.as_ptr());
        let i = CreateIconIndirect(&Icone { e_icone: 1, x: 0, y: 0, mascara, cor: d.imagem });
        DeleteObject(mascara);
        i
    }
}

/// Registra um tipo de janela.
pub fn registrar(nome: &str, estilo: u32, funcao: Janelar, icone: H) -> io::Result<()> {
    let nome = largo(nome);
    let c = Classe {
        tamanho: size_of::<Classe>() as u32, estilo, funcao, extras: [0; 2],
        programa: unsafe { GetModuleHandleW(std::ptr::null()) }, icone, cursor: 0, fundo: 0,
        menu: std::ptr::null(), nome: nome.as_ptr(), icone_pequeno: 0,
    };
    match unsafe { RegisterClassExW(&c) } {
        0 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}

/// Cria uma janela, ainda escondida.
pub fn criar(ex: u32, classe: &str, nome: &str, estilo: u32, r: Retangulo) -> io::Result<H> {
    let (classe, nome) = (largo(classe), largo(nome));
    certo(unsafe {
        CreateWindowExW(ex, classe.as_ptr(), nome.as_ptr(), estilo, r.x0, r.y0, r.x1 - r.x0, r.y1 - r.y0,
            0, 0, GetModuleHandleW(std::ptr::null()), 0)
    })
}

// A janela da apresentação

/// A última janela de outro programa que esteve na frente.
static ANTERIOR: AtomicUsize = AtomicUsize::new(0);

/// Uma janela comum, de outro programa: nem a barra de tarefas nem a área de trabalho.
fn serve(h: H) -> bool {
    const DO_SISTEMA: [&str; 7] = [
        "Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "NotifyIconOverflowWindow",
        "TopLevelWindowForOverflowXamlIsland", "XamlExplorerHostIslandWindow",
    ];
    const ESTILO_EXTRA: i32 = -20;
    const FERRAMENTA_OU_SEM_FOCO: isize = 0x80 | 0x0800_0000;
    const DISFARCADA: u32 = 14; // aberta, mas noutra área de trabalho
    unsafe {
        let (mut processo, mut disfarcada) = (0, 0);
        GetWindowThreadProcessId(h, &mut processo);
        let mut b = [0u16; 64];
        let n = GetClassNameW(h, b.as_mut_ptr(), b.len() as i32).max(0) as usize;
        DwmGetWindowAttribute(h, DISFARCADA, &mut disfarcada, 4);
        IsWindowVisible(h) != 0 && processo != GetCurrentProcessId() && disfarcada == 0
            && GetWindowTextLengthW(h) > 0
            && GetWindowLongPtrW(h, ESTILO_EXTRA) & FERRAMENTA_OU_SEM_FOCO == 0
            && !DO_SISTEMA.contains(&String::from_utf16_lossy(&b[..n]).as_str())
    }
}

/// Guarda quem está na frente, para o foco poder voltar.
pub fn anotar_a_da_frente() {
    let h = unsafe { GetForegroundWindow() };
    if h != 0 && h != ANTERIOR.load(Ordering::Relaxed) && serve(h) {
        ANTERIOR.store(h, Ordering::Relaxed);
    }
}

/// Devolve o foco à janela que estava na frente antes da nossa.
pub fn voltar_para_a_anterior() -> bool {
    const PROXIMA: u32 = 2;
    const RESTAURAR: i32 = 9;
    unsafe {
        let mut h = ANTERIOR.load(Ordering::Relaxed);
        if h == 0 || IsWindow(h) == 0 || !serve(h) {
            // A de cima entre as outras.
            h = GetTopWindow(0);
            while h != 0 && !(serve(h) && IsIconic(h) == 0) {
                h = GetWindow(h, PROXIMA);
            }
        }
        if h == 0 {
            return false;
        }
        if IsIconic(h) != 0 {
            ShowWindow(h, RESTAURAR);
        }
        SetForegroundWindow(h) != 0
    }
}

// Textos para quem abriu o programa

/// Usa o terminal de onde o programa foi aberto, se houver um.
pub fn usar_o_terminal() {
    unsafe { AttachConsole(u32::MAX) };
}

/// Escreve no terminal ou, sem ele, mostra uma caixa.
pub fn dizer(texto: &str, erro: bool) {
    let qual = if erro { -12i32 } else { -11 };
    if certo(unsafe { GetStdHandle(qual as u32) }).is_ok() {
        return if erro { eprintln!("{texto}") } else { println!("{texto}") };
    }
    let (texto, titulo) = (largo(texto), largo("Apresentador H100"));
    unsafe { MessageBoxW(0, texto.as_ptr(), titulo.as_ptr(), if erro { 0x10 } else { 0x40 }) };
}
