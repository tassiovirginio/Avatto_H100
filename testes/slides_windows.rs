//! Apresentação de mentira para os testes no Windows, e a visão de fora das janelas abertas.
//!
//! slides ARQUIVO     abre em tela cheia e anota cada tecla e cada clique
//! janelas            conta as janelas, da mais alta para a mais baixa
//! focar CLASSE       põe a janela na frente
//! subir CLASSE       deixa a janela por cima de todas

#[cfg(not(windows))]
fn main() {
    eprintln!("só no Windows");
}

#[cfg(windows)]
fn main() {
    windows::main();
}

#[cfg(windows)]
mod windows {
    use h100_apresentador::desenho::{opaca, Fontes, Lado, Tela};
    use h100_apresentador::win::*;
    use std::cell::RefCell;
    use std::fs::{File, OpenOptions};
    use std::io::Write;
    use std::ptr::null;

    const SLIDES: &str = "TesteSlides";

    thread_local! {
        static ANOTA: RefCell<Option<File>> = const { RefCell::new(None) };
        static IMAGEM: RefCell<Option<Dib>> = const { RefCell::new(None) };
    }

    pub fn main() {
        unsafe { SetProcessDpiAwarenessContext(-4) };
        let args: Vec<String> = std::env::args().skip(1).collect();
        match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
            ["slides", arquivo] => slides(arquivo),
            ["janelas"] => janelas(),
            ["focar", classe] => unsafe {
                let nome = largo(classe);
                SetForegroundWindow(FindWindowW(nome.as_ptr(), null()));
            },
            ["subir", classe] => unsafe {
                let nome = largo(classe);
                SetWindowPos(FindWindowW(nome.as_ptr(), null()), usize::MAX, 0, 0, 0, 0, 1 | 2 | 0x10);
            },
            _ => panic!("não entendi"),
        }
    }

    fn janelas() {
        unsafe {
            let (mut h, frente) = (GetTopWindow(0), GetForegroundWindow());
            while h != 0 {
                let mut b = [0u16; 100];
                let n = GetClassNameW(h, b.as_mut_ptr(), 100).max(0) as usize;
                let mut r = Retangulo::default();
                GetWindowRect(h, &mut r);
                println!("{}\t{}\t{}\t{}\t{} {} {} {}", String::from_utf16_lossy(&b[..n]), IsWindowVisible(h),
                    (h == frente) as u8, GetWindowLongPtrW(h, -20), r.x0, r.y0, r.x1, r.y1);
                h = GetWindow(h, 2);
            }
        }
    }

    fn anotar(t: String) {
        ANOTA.with(|a| writeln!(a.borrow_mut().as_mut().unwrap(), "{t}").unwrap());
    }

    unsafe extern "system" fn mensagem(h: H, m: u32, w: usize, l: isize) -> isize {
        let nome = match (m, w) {
            (0x100, 0x22) => "Page_Down".into(),
            (0x100, 0x21) => "Page_Up".into(),
            (0x100, 0x74) => "F5".into(),
            (0x100, 0x1B) => "Escape".into(),
            (0x100, _) => format!("tecla-{w:x}"),
            (0x201, _) => format!("clique-{}-{}", l as i16, (l >> 16) as i16),
            (0x0F, _) => unsafe {
                let mut p = Pintura::default();
                let dc = BeginPaint(h, &mut p);
                IMAGEM.with(|i| if let Some(d) = &*i.borrow() {
                    BitBlt(dc, 0, 0, d.w as i32, d.h as i32, d.dc, 0, 0, 0x00CC_0020);
                });
                EndPaint(h, &p);
                return 0;
            },
            (0x20, _) => unsafe {
                SetCursor(LoadCursorW(0, 32512));
                return 1;
            },
            _ => return unsafe { DefWindowProcW(h, m, w, l) },
        };
        anotar(nome);
        0
    }

    fn slides(arquivo: &str) {
        let (w, a) = unsafe { (GetSystemMetrics(0), GetSystemMetrics(1)) };
        ANOTA.set(Some(OpenOptions::new().create(true).append(true).open(arquivo).unwrap()));
        let mut d = Dib::nova(w as usize, a as usize).unwrap();
        let mut f = Fontes::novas();
        let mut t = Tela::nova(d.pontos(), w as usize, a as usize, 1.0);
        t.limpar(opaca(0xFFFFFF));
        t.texto(&mut f.forte, "Resultados do semestre", 100.0, 150.0, 58.0, opaca(0x1A5FB4), Lado::Esquerda);
        for (i, linha) in ["Mais alunos nas oficinas", "Três turmas novas", "Material todo revisado"].iter().enumerate() {
            t.texto(&mut f.normal, &format!("•  {linha}"), 100.0, 235.0 + 60.0 * i as f32, 32.0, opaca(0x1C1C24), Lado::Esquerda);
        }
        IMAGEM.set(Some(d));
        registrar(SLIDES, 0, mensagem, 0).unwrap();
        let h = criar(0, SLIDES, "Slides", 0x8000_0000, Retangulo { x0: 0, y0: 0, x1: w, y1: a }).unwrap();
        unsafe {
            ShowWindow(h, 5);
            SetForegroundWindow(h);
            let mut m = Mensagem::default();
            while GetMessageW(&mut m, 0, 0, 0) > 0 {
                DispatchMessageW(&m);
            }
        }
    }
}
