//! O ícone perto do relógio. Tem uma linha de execução só dele: um menu aberto prende quem o
//! abriu, e os efeitos não podem parar.

use super::{desenho, Estado, Pedido};
use crate::win::*;
use std::cell::RefCell;
use std::io;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

const CLASSE: &str = "H100ApresentadorBandeja";
const DO_ICONE: u32 = 0x8001;
const MUDOU: u32 = 0x8002;
const FECHAR: u32 = 0x8003;

pub struct Bandeja {
    estado: Arc<Mutex<Estado>>,
    pedidos: Receiver<Pedido>,
    janela: H,
    linha: Option<JoinHandle<()>>,
}

/// O que a janela escondida do ícone precisa.
struct Dela {
    estado: Arc<Mutex<Estado>>,
    pedidos: Sender<Pedido>,
    /// Quem avisar quando houver um pedido, e com qual mensagem.
    avisar: (H, u32),
    dados: Box<DadosDoIcone>,
    na_barra: bool,
    cor: u32,
    /// A mensagem de quando a barra de tarefas abre, também depois de ela travar.
    barra_abriu: u32,
}

thread_local! {
    static DELA: RefCell<Option<Dela>> = const { RefCell::new(None) };
}

impl Bandeja {
    /// `avisar` recebe a mensagem `codigo` quando a pessoa pedir algo.
    pub fn abrir(avisar: H, codigo: u32) -> io::Result<Self> {
        let estado = Arc::new(Mutex::new(Estado::default()));
        let (manda, pedidos) = channel();
        let (pronta, espera) = channel();
        let dele = estado.clone();
        let linha = std::thread::spawn(move || {
            let feita = preparar(dele, manda, (avisar, codigo));
            let parar = feita.is_err();
            let _ = pronta.send(feita);
            if parar {
                return;
            }
            let mut m = Mensagem::default();
            while unsafe { GetMessageW(&mut m, 0, 0, 0) } > 0 {
                unsafe { DispatchMessageW(&m) };
            }
        });
        let janela = espera.recv().map_err(io::Error::other)??;
        Ok(Bandeja { estado, pedidos, janela, linha: Some(linha) })
    }

    pub fn mostrar(&mut self, novo: Estado) -> io::Result<()> {
        let mut atual = self.estado.lock().unwrap();
        if *atual != novo {
            *atual = novo;
            unsafe { PostMessageW(self.janela, MUDOU, 0, 0) };
        }
        Ok(())
    }

    /// O que a pessoa pediu desde a última vez.
    pub fn atender(&mut self) -> io::Result<Vec<Pedido>> {
        Ok(self.pedidos.try_iter().collect())
    }
}

impl Drop for Bandeja {
    fn drop(&mut self) {
        unsafe { PostMessageW(self.janela, FECHAR, 0, 0) };
        if let Some(l) = self.linha.take() {
            let _ = l.join();
        }
    }
}

fn preparar(estado: Arc<Mutex<Estado>>, pedidos: Sender<Pedido>, avisar: (H, u32)) -> io::Result<H> {
    static UMA_VEZ: Mutex<bool> = Mutex::new(false);
    let mut feito = UMA_VEZ.lock().unwrap();
    if !*feito {
        registrar(CLASSE, 0, mensagem, 0)?;
        *feito = true;
    }
    drop(feito);
    let janela = criar(0, CLASSE, "h100-bandeja", 0, Retangulo::default())?;
    let nome = largo("TaskbarCreated");
    let barra_abriu = unsafe { RegisterWindowMessageW(nome.as_ptr()) };
    let dados = Box::new(DadosDoIcone {
        tamanho: size_of::<DadosDoIcone>() as u32, janela, numero: 1, tem: 1 | 2 | 4 | 0x80,
        aviso: DO_ICONE, icone: 0, dica: [0; 128], estado: [0; 2], texto: [0; 256], versao: 4,
        titulo: [0; 64], modo: 0, guid: Guid::default(), balao: 0,
    });
    DELA.set(Some(Dela { estado, pedidos, avisar, dados, na_barra: false, cor: 0, barra_abriu }));
    com(Dela::atualizar);
    Ok(janela)
}

/// Usa os dados desta linha. As chamadas que esperam a pessoa ficam de fora.
fn com<T>(f: impl FnOnce(&mut Dela) -> T) -> Option<T> {
    DELA.with(|d| d.try_borrow_mut().ok()?.as_mut().map(f))
}

impl Dela {
    fn atualizar(&mut self) {
        const POR: u32 = 0;
        const MUDAR: u32 = 1;
        const VERSAO: u32 = 4;
        let (cor, dica) = {
            let e = self.estado.lock().unwrap();
            (e.cor(), format!("Apresentador H100\n{}", e.detalhe()))
        };
        let velho = self.dados.icone;
        if cor != self.cor || velho == 0 {
            let n = unsafe { GetSystemMetrics(49) }.max(16) as usize;
            self.dados.icone = icone(n, &desenho(n, cor));
            self.cor = cor;
        }
        self.dados.dica = [0; 128];
        let texto: Vec<u16> = dica.encode_utf16().take(127).collect();
        self.dados.dica[..texto.len()].copy_from_slice(&texto);
        unsafe {
            if !self.na_barra || Shell_NotifyIconW(MUDAR, &*self.dados) == 0 {
                self.na_barra = Shell_NotifyIconW(POR, &*self.dados) != 0;
                if self.na_barra {
                    Shell_NotifyIconW(VERSAO, &*self.dados);
                    KillTimer(self.dados.janela, 1);
                } else {
                    // Logo depois de ligar o computador, a barra ainda não abriu.
                    SetTimer(self.dados.janela, 1, 2000, 0);
                }
            }
            if velho != 0 && velho != self.dados.icone {
                DestroyIcon(velho);
            }
        }
    }

    fn pedir(&mut self, p: Pedido) {
        let _ = self.pedidos.send(p);
        unsafe { PostMessageW(self.avisar.0, self.avisar.1, 0, 0) };
    }
}

/// Mostra o menu e espera a escolha.
fn menu(janela: H, x: i32, y: i32) {
    const LINHA: u32 = 0x800;
    const DEVOLVE_BOTAO_DIREITO: u32 = 0x100 | 0x80 | 2;
    let Some(itens) = com(|d| d.estado.lock().unwrap().itens()) else { return };
    let escolha = unsafe {
        let m = CreatePopupMenu();
        for (n, texto, _) in &itens {
            // Um & no texto viraria sublinhado.
            let t = largo(texto.replace('&', "&&"));
            AppendMenuW(m, if texto.is_empty() { LINHA } else { 0 }, *n as usize, t.as_ptr());
        }
        // Sem a frente, o menu não fecha ao clicar fora.
        SetForegroundWindow(janela);
        let n = TrackPopupMenuEx(m, DEVOLVE_BOTAO_DIREITO, x, y, janela, 0);
        PostMessageW(janela, 0, 0, 0);
        DestroyMenu(m);
        n
    };
    let pedido = itens.into_iter().find(|i| i.0 == escolha && escolha != 0).and_then(|i| i.2);
    // Os botões do passador têm de voltar a chegar nos slides. Quem clicou noutra janela para
    // fechar o menu já escolheu a dele.
    if pedido != Some(Pedido::Abrir) && unsafe { GetForegroundWindow() } == janela {
        voltar_para_a_anterior();
    }
    if let Some(p) = pedido {
        com(|d| d.pedir(p));
    }
}

unsafe extern "system" fn mensagem(h: H, m: u32, w: usize, l: isize) -> isize {
    const CLIQUE: u32 = 0x400;
    const TECLA: u32 = 0x401;
    const MENU: u32 = 0x7B;
    match m {
        DO_ICONE => {
            match l as u32 & 0xFFFF {
                CLIQUE | TECLA => {
                    com(|d| d.pedir(Pedido::Abrir));
                }
                MENU => menu(h, w as i16 as i32, (w >> 16) as i16 as i32),
                _ => {}
            }
            0
        }
        MUDOU | 0x113 => {
            com(Dela::atualizar);
            0
        }
        FECHAR => {
            unsafe { EndMenu() };
            if let Some(d) = DELA.take() {
                unsafe {
                    Shell_NotifyIconW(2, &*d.dados);
                    DestroyIcon(d.dados.icone);
                }
            }
            unsafe {
                DestroyWindow(h);
                PostQuitMessage(0);
            }
            0
        }
        _ => {
            if com(|d| {
                let abriu = m == d.barra_abriu;
                if abriu {
                    d.na_barra = false;
                    d.atualizar();
                }
                abriu
            }) == Some(true) {
                return 0;
            }
            unsafe { DefWindowProcW(h, m, w, l) }
        }
    }
}
