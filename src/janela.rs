//! Desenha a janela do aplicativo e diz em que a pessoa clicou.

use crate::config::Config;
use crate::controle::{Apoio, ANEL, APOIOS, CAIXA, CORTINA, DESFOQUE, EFEITOS, FAIXA, HOLOFOTE, LUPA, RASTRO, TINTA};
use crate::desenho::{efeito, onda, opaca, raio, ret, Fontes, Imagem, Lado, Ret, Tela};
use crate::fonte::Fonte;
use crate::simulador::Botao;
use crate::tinta;
use crate::VERSAO;

#[cfg(unix)]
const AJUDA_DOS_EFEITOS: &str = "Os marcados aparecem na aba Apresentar, no ícone da barra e nos atalhos.";
#[cfg(windows)]
const AJUDA_DOS_EFEITOS: &str = "Os marcados aparecem na aba Apresentar, no ícone perto do relógio e nos atalhos.";
#[cfg(unix)]
const AJUDA_DE_FECHAR: &str = "O aplicativo continua atendendo o passador. Abra de novo pelo ícone na barra ou pelo menu.";
#[cfg(windows)]
const AJUDA_DE_FECHAR: &str = "O aplicativo continua atendendo o passador. Abra de novo pelo ícone perto do relógio.";

const FUNDO: u32 = opaca(0xF6F6F8);
const CARTAO: u32 = opaca(0xFFFFFF);
const BORDA: u32 = opaca(0xDCDCE2);
const TEXTO: u32 = opaca(0x26262B);
const APAGADO: u32 = opaca(0x64646E);
const DESTAQUE: u32 = opaca(0x1A64C4);
const CINZA: u32 = opaca(0xE6E6EB);
const TOPO: f32 = 52.0;
const CORES: [u32; 6] = [0xFF2020, 0x00D020, 0x2080FF, 0xFFD000, 0xFF40D0, 0xFFFFFF];
/// O que cada efeito do ponteiro faz, na ordem de `EFEITOS`.
const EXPLICA: [&str; EFEITOS.len()] = [
    "Escurece a tela e deixa um círculo aceso.",
    "Aumenta o que está debaixo do ponteiro.",
    "Um ponto de luz.",
    "Escurece a tela e deixa acesa a linha que você está lendo.",
    "Um ponto de luz com uma cauda que some em menos de 1 segundo.",
    "Risca enquanto você segura o botão. O traço some depois de 4 segundos.",
    "Escurece a tela e deixa uma caixa acesa.",
    "Desfoca tudo em volta do círculo.",
    "Um anel em volta do ponteiro, sem escurecer. Solta uma onda ao aparecer e ao clicar.",
    "Cobre o slide do ponteiro para baixo. Desça a mão para revelar.",
];
const BOTOES: [(&str, &str); 6] = [
    ("Cima", "Clique: slide anterior. Segurar: tela preta, ou sair do efeito de tela aberto."),
    ("Baixo", "Clique: próximo slide. Segurar: iniciar ou sair da apresentação."),
    ("Círculo", "Clique: botão do mouse. Segurar: mostra o efeito e move o ponteiro com o pulso. Clique duplo: troca entre os efeitos marcados."),
    ("Círculo + cima ou baixo", "Segure o círculo por 1 segundo e aperte: diminui ou aumenta o efeito."),
    ("Lateral", "Clique: mostra os minutos restantes no visor. Segurar: troca de janela."),
    ("Visor", "LO: bateria fraca. AP: pareando. CA: calibrando."),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tecla {
    Proximo,
    Anterior,
    Iniciar,
    Sair,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Medida {
    Tamanho,
    Escuridao,
    Zoom,
    Velocidade,
    Minutos,
    Pausa,
}

impl Medida {
    /// Menor, maior e passo.
    pub fn limites(self) -> (f32, f32, f32) {
        match self {
            Medida::Tamanho => (0.0, 100.0, 2.0),
            Medida::Escuridao => (10.0, 95.0, 5.0),
            Medida::Zoom => (1.5, 4.0, 0.25),
            Medida::Velocidade => (0.0, 100.0, 5.0),
            Medida::Minutos => (1.0, 199.0, 1.0),
            Medida::Pausa => (1.0, 60.0, 1.0),
        }
    }

    pub fn ler(self, c: &Config) -> f32 {
        match self {
            Medida::Tamanho => c.tamanho as f32,
            Medida::Escuridao => c.escuridao as f32,
            Medida::Zoom => c.zoom,
            Medida::Velocidade => c.velocidade as f32,
            Medida::Minutos => c.minutos as f32,
            Medida::Pausa => c.pausa as f32,
        }
    }

    pub fn mudar(self, c: &mut Config, v: f32) {
        let (menor, maior, passo) = self.limites();
        let v = (menor + ((v - menor) / passo).round() * passo).clamp(menor, maior);
        match self {
            Medida::Tamanho => c.tamanho = v as u8,
            Medida::Escuridao => c.escuridao = v as u8,
            Medida::Zoom => c.zoom = v,
            Medida::Velocidade => c.velocidade = v as u8,
            Medida::Minutos => c.minutos = v as u8,
            Medida::Pausa => c.pausa = v as u8,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Acao {
    Aba(usize),
    Fechar,
    Tecla(Tecla),
    Preta,
    Testar,
    Tempo,
    Somar(Medida, f32),
    Barra(Medida),
    Simular,
    Aparelho(Botao),
    /// Escolhe um efeito do ponteiro.
    Efeito(u8),
    /// Marca ou desmarca.
    Marcar(u8),
    MarcarApoio(Apoio),
    Apoio(Apoio),
    Limpar,
    Contorno,
    Cor(u32),
    Cursor,
    Antiperda,
    Autostart,
    Encerrar,
}

/// Tudo o que a janela mostra. Se não mudou, não precisa desenhar de novo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Visao {
    pub config: Config,
    pub situacao: String,
    pub detalhe: String,
    pub problema: String,
    pub recado: String,
    pub ligado: bool,
    pub simulando: bool,
    pub pode_simular: bool,
    pub preta: bool,
    pub apoio: Option<Apoio>,
    /// Há riscos ou borrões na tela.
    pub riscado: bool,
    pub testando: bool,
    pub alarme: bool,
    pub segundos: u64,
    pub autostart: bool,
}

struct Area {
    r: Ret,
    acao: Acao,
    /// Fica na barra do topo, fora da rolagem.
    fixa: bool,
}

#[derive(Default)]
pub struct Janela {
    pub aba: usize,
    rolagem: f32,
    altura: f32,
    vista: f32,
    areas: Vec<Area>,
    foco: Option<usize>,
    mouse: Option<(f32, f32)>,
    apertada: Option<(Acao, Ret)>,
}

/// Divide o texto em linhas que cabem na largura.
fn quebrar(f: &Fonte, texto: &str, px: f32, largura: f32) -> Vec<String> {
    let mut linhas = vec![String::new()];
    for p in texto.split_whitespace() {
        let atual = linhas.last_mut().unwrap();
        let junto = if atual.is_empty() { p.to_string() } else { format!("{atual} {p}") };
        if atual.is_empty() || f.largura(&junto, px) <= largura {
            *atual = junto;
        } else {
            linhas.push(p.to_string());
        }
    }
    linhas
}

/// O que é preciso para desenhar uma página: a tela, as letras e onde se está.
struct Pagina<'a, 'b> {
    t: &'a mut Tela<'b>,
    f: &'a mut Fontes,
    v: &'a Visao,
    x: f32,
    w: f32,
    y: f32,
}

impl Janela {
    fn topo(&self, v: &Visao) -> f32 {
        TOPO + if v.problema.is_empty() { 0.0 } else { 40.0 }
    }

    pub fn desenhar(&mut self, t: &mut Tela, f: &mut Fontes, v: &Visao) {
        let (w, h) = (t.w as f32 / t.escala, t.h as f32 / t.escala);
        self.areas.clear();
        t.limpar(FUNDO);
        self.vista = h - self.topo(v);
        self.rolagem = self.rolagem.clamp(0.0, (self.altura - self.vista).max(0.0));

        let largura = (w - 32.0).min(560.0);
        let topo = self.topo(v);
        let mut p =
            Pagina { t, f, v, x: (w - largura) / 2.0, w: largura, y: topo + 16.0 - self.rolagem };
        p.t.cortar(ret(0.0, topo, w, h - topo));
        match self.aba {
            0 => self.apresentar(&mut p),
            1 => self.efeitos(&mut p),
            _ => self.aparelho(&mut p),
        }
        self.altura = p.y + self.rolagem - topo + 12.0;
        p.t.sem_corte();
        if self.altura > self.vista {
            let tam = (self.vista * self.vista / self.altura).max(30.0);
            let y = topo + self.rolagem / (self.altura - self.vista) * (self.vista - tam);
            p.t.caixa(ret(w - 8.0, y, 4.0, tam), 2.0, opaca(0xB8B8C2));
        }
        self.barra_do_topo(&mut p, w);
        if !v.recado.is_empty() {
            let l = p.f.normal.largura(&v.recado, 14.0) + 36.0;
            p.t.caixa(ret((w - l) / 2.0, h - 62.0, l, 40.0), 20.0, opaca(0x33333A));
            p.t.texto(&mut p.f.normal, &v.recado, w / 2.0, h - 37.0, 14.0, opaca(0xFFFFFF), Lado::Meio);
        }
    }

    fn area(&mut self, p: &mut Pagina, r: Ret, acao: Acao) {
        if self.foco == Some(self.areas.len()) {
            p.t.borda(r.menor(-3.0), 12.0, 2.0, DESTAQUE);
        }
        self.areas.push(Area { r, acao, fixa: false });
    }

    /// Escurece um pouco quando o mouse passa ou aperta.
    fn tom(&self, r: Ret, acao: Acao, cor: u32) -> u32 {
        let aqui = self.mouse.is_some_and(|(x, y)| r.contem(x, y));
        let menos = match (aqui, self.apertada) {
            (true, Some((a, _))) if a == acao => 30,
            (true, None) => 12,
            _ => 0,
        };
        let canal = |d: u32| (cor >> d & 255).saturating_sub(menos) << d;
        cor & 0xFF00_0000 | canal(16) | canal(8) | canal(0)
    }

    fn botao(&mut self, p: &mut Pagina, r: Ret, texto: &str, acao: Acao, cheio: bool) {
        let cor = self.tom(r, acao, if cheio { DESTAQUE } else { CINZA });
        p.t.caixa(r, 9.0, cor);
        let tinta = if cheio { opaca(0xFFFFFF) } else { TEXTO };
        p.t.texto(&mut p.f.forte, texto, r.x + r.w / 2.0, r.y + r.h / 2.0 + 5.0, 14.0, tinta, Lado::Meio);
        self.area(p, r, acao);
    }

    /// Botões do mesmo tamanho, lado a lado.
    fn botoes(&mut self, p: &mut Pagina, altura: f32, itens: &[(&str, Acao, bool)]) {
        let w = (p.w - 8.0 * (itens.len() - 1) as f32) / itens.len() as f32;
        for (i, (texto, acao, cheio)) in itens.iter().enumerate() {
            let r = ret(p.x + i as f32 * (w + 8.0), p.y, w, altura);
            self.botao(p, r, texto, *acao, *cheio);
        }
        p.y += altura + 8.0;
    }

    fn titulo(&self, p: &mut Pagina, texto: &str, descricao: &str) {
        p.y += 14.0;
        p.t.texto(&mut p.f.forte, texto, p.x, p.y + 12.0, 15.0, TEXTO, Lado::Esquerda);
        p.y += 24.0;
        if !descricao.is_empty() {
            for l in quebrar(&p.f.normal, descricao, 13.0, p.w) {
                p.t.texto(&mut p.f.normal, &l, p.x, p.y + 9.0, 13.0, APAGADO, Lado::Esquerda);
                p.y += 18.0;
            }
            p.y += 4.0;
        }
    }

    /// Um cartão com título e explicação. Devolve o espaço livre à direita.
    fn linha(&self, p: &mut Pagina, titulo: &str, texto: &str, direita: f32) -> Ret {
        let linhas = match texto {
            "" => vec![],
            _ => quebrar(&p.f.normal, texto, 13.0, p.w - 28.0 - direita - 12.0),
        };
        let h = (30.0 + 18.0 * linhas.len() as f32).max(if direita > 0.0 { 52.0 } else { 34.0 }) + 6.0;
        p.t.caixa(ret(p.x, p.y, p.w, h), 10.0, CARTAO);
        p.t.borda(ret(p.x, p.y, p.w, h), 10.0, 1.0, BORDA);
        let mut y = p.y + (h - 18.0 * linhas.len() as f32 - 15.0) / 2.0 + 12.0;
        p.t.texto(&mut p.f.normal, titulo, p.x + 14.0, y, 15.0, TEXTO, Lado::Esquerda);
        for l in linhas {
            y += 18.0;
            p.t.texto(&mut p.f.normal, &l, p.x + 14.0, y, 13.0, APAGADO, Lado::Esquerda);
        }
        let r = ret(p.x + p.w - 14.0 - direita, p.y, direita, h);
        p.y += h + 6.0;
        r
    }

    fn barra(&mut self, p: &mut Pagina, titulo: &str, m: Medida, pontas: &str) {
        let r = self.linha(p, titulo, pontas, 250.0);
        let (menor, maior, _) = m.limites();
        let v = m.ler(&p.v.config);
        let texto = match m {
            Medida::Zoom => format!("{v}x").replace('.', ","),
            Medida::Pausa => format!("{v} min"),
            _ => format!("{v}%"),
        };
        let meio = r.y + r.h / 2.0;
        p.t.texto(&mut p.f.normal, &texto, r.x + r.w, meio + 5.0, 13.0, APAGADO, Lado::Direita);
        let trilho = ret(r.x, meio - 14.0, 194.0, 28.0);
        let onde = trilho.x + 10.0 + (v - menor) / (maior - menor) * (trilho.w - 20.0);
        p.t.caixa(ret(trilho.x, meio - 2.0, trilho.w, 4.0), 2.0, BORDA);
        p.t.caixa(ret(trilho.x, meio - 2.0, onde - trilho.x, 4.0), 2.0, DESTAQUE);
        p.t.caixa(ret(onde - 9.0, meio - 9.0, 18.0, 18.0), 9.0, DESTAQUE);
        p.t.caixa(ret(onde - 6.0, meio - 6.0, 12.0, 12.0), 6.0, CARTAO);
        self.area(p, trilho, Acao::Barra(m));
    }

    fn chave(&mut self, p: &mut Pagina, titulo: &str, texto: &str, ligada: bool, acao: Acao) {
        let r = self.linha(p, titulo, texto, 48.0);
        let c = ret(r.x, r.y + r.h / 2.0 - 13.0, 48.0, 26.0);
        p.t.caixa(c, 13.0, self.tom(c, acao, if ligada { DESTAQUE } else { opaca(0xB4B4BE) }));
        let x = if ligada { c.x + 25.0 } else { c.x + 3.0 };
        p.t.caixa(ret(x, c.y + 3.0, 20.0, 20.0), 10.0, CARTAO);
        self.area(p, c, acao);
    }

    fn quadradinho(&self, p: &mut Pagina, r: Ret, marcado: bool, acao: Acao) {
        p.t.caixa(r, 6.0, self.tom(r, acao, if marcado { DESTAQUE } else { CARTAO }));
        if marcado {
            let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            p.t.traco((x - 5.0, y + 0.5), (x - 1.5, y + 4.0), 2.4, CARTAO);
            p.t.traco((x - 1.5, y + 4.0), (x + 5.0, y - 4.0), 2.4, CARTAO);
        } else {
            p.t.borda(r, 6.0, 1.5, opaca(0x8A8A95));
        }
    }

    /// Os efeitos do ponteiro em duas colunas: o quadradinho marca, o nome escolhe.
    fn lista_do_ponteiro(&mut self, p: &mut Pagina) {
        let c = &p.v.config;
        let w = (p.w - 8.0) / 2.0;
        for (i, nome) in EFEITOS.into_iter().enumerate() {
            let e = i as u8;
            let (marcado, atual) = (c.efeitos >> e & 1 == 1, c.escolhido() == Some(e));
            let r = ret(p.x + (i % 2) as f32 * (w + 8.0), p.y, w, 40.0);
            let nome_em = ret(r.x + 42.0, r.y, w - 42.0, r.h);
            p.t.caixa(r, 10.0, if atual { opaca(0xE3EDFB) } else { CARTAO });
            p.t.borda(r, 10.0, if atual { 2.0 } else { 1.0 }, if atual { DESTAQUE } else { BORDA });
            let q = ret(r.x + 12.0, r.y + 9.0, 22.0, 22.0);
            self.quadradinho(p, q, marcado, Acao::Marcar(e));
            self.area(p, ret(r.x, r.y, 42.0, r.h), Acao::Marcar(e));
            let cor = if marcado { TEXTO } else { APAGADO };
            let f = if atual { &mut p.f.forte } else { &mut p.f.normal };
            p.t.texto(f, nome, nome_em.x + 2.0, r.y + 25.0, 14.0, cor, Lado::Esquerda);
            self.area(p, nome_em, Acao::Efeito(e));
            if i % 2 == 1 || i + 1 == EFEITOS.len() {
                p.y += 46.0;
            }
        }
    }

    fn marcavel(&mut self, p: &mut Pagina, titulo: &str, texto: &str, marcado: bool, acao: Acao) {
        let r = self.linha(p, titulo, texto, 34.0);
        let q = ret(r.x + 12.0, r.y + r.h / 2.0 - 11.0, 22.0, 22.0);
        self.quadradinho(p, q, marcado, acao);
        self.area(p, ret(p.x, r.y, p.w, r.h), acao);
    }

    fn cores(&mut self, p: &mut Pagina) {
        let atual = p.v.config.cor;
        let r = self.linha(p, "Cor", "Laser, tinta, anel, marca-texto e quadro", 36.0 * CORES.len() as f32);
        for (i, cor) in CORES.into_iter().enumerate() {
            let b = ret(r.x + 36.0 * i as f32 + 6.0, r.y + r.h / 2.0 - 14.0, 28.0, 28.0);
            p.t.caixa(b.menor(3.0), 11.0, opaca(cor));
            p.t.borda(b.menor(3.0), 11.0, 1.0, APAGADO);
            if cor == atual {
                p.t.borda(b.menor(-1.0), 15.0, 2.5, TEXTO);
            }
            self.area(p, b, Acao::Cor(cor));
        }
    }

    fn barra_do_topo(&mut self, p: &mut Pagina, w: f32) {
        let v = p.v;
        p.t.caixa(ret(0.0, 0.0, w, TOPO), 0.0, CARTAO);
        p.t.caixa(ret(0.0, TOPO - 1.0, w, 1.0), 0.0, BORDA);
        let n = self.areas.len();
        let nomes = ["Apresentar", "Efeitos", "Aparelho"];
        let l = ((w - 70.0) / 3.0).min(120.0);
        for (i, nome) in nomes.into_iter().enumerate() {
            let r = ret(w / 2.0 - 1.5 * l + i as f32 * l + 2.0, 9.0, l - 4.0, 34.0);
            if self.aba == i {
                p.t.caixa(r, 9.0, CINZA);
            }
            let cor = if self.aba == i { TEXTO } else { APAGADO };
            p.t.texto(&mut p.f.forte, nome, r.x + r.w / 2.0, 31.0, 14.0, cor, Lado::Meio);
            self.area(p, r, Acao::Aba(i));
        }
        let r = ret(w - 42.0, 10.0, 32.0, 32.0);
        p.t.caixa(r, 16.0, self.tom(r, Acao::Fechar, CINZA));
        let (x, y) = (r.x + 16.0, r.y + 16.0);
        p.t.traco((x - 4.5, y - 4.5), (x + 4.5, y + 4.5), 2.0, TEXTO);
        p.t.traco((x - 4.5, y + 4.5), (x + 4.5, y - 4.5), 2.0, TEXTO);
        self.area(p, r, Acao::Fechar);
        for a in &mut self.areas[n..] {
            a.fixa = true;
        }
        if !v.problema.is_empty() {
            p.t.caixa(ret(0.0, TOPO, w, 40.0), 0.0, opaca(0xFFE9A8));
            p.t.texto(&mut p.f.normal, &v.problema, w / 2.0, TOPO + 25.0, 13.0, TEXTO, Lado::Meio);
        }
    }

    // Páginas

    fn apresentar(&mut self, p: &mut Pagina) {
        let v = p.v;
        let r = self.linha(p, &v.situacao, &v.detalhe, if v.pode_simular { 150.0 } else { 14.0 });
        if v.pode_simular {
            let texto = if v.simulando { "Sair da simulação" } else { "Simular" };
            self.botao(p, ret(r.x, r.y + r.h / 2.0 - 17.0, r.w, 34.0), texto, Acao::Simular, false);
        } else {
            let cor = opaca(if v.ligado { 0x2EA043 } else { 0xB4B4BE });
            p.t.caixa(ret(r.x, r.y + r.h / 2.0 - 7.0, 14.0, 14.0), 7.0, cor);
        }

        self.titulo(p, "Slides", "Os comandos vão para a janela que você usou por último.");
        let tecla = Acao::Tecla;
        self.botoes(p, 52.0, &[("Anterior", tecla(Tecla::Anterior), false), ("Próximo", tecla(Tecla::Proximo), true)]);
        let preta = if v.preta { "Sair da preta" } else { "Tela preta" };
        self.botoes(p, 38.0, &[
            ("Iniciar (F5)", tecla(Tecla::Iniciar), false),
            ("Sair (Esc)", tecla(Tecla::Sair), false),
            (preta, Acao::Preta, v.preta),
        ]);
        let teste = match (v.testando, v.config.escolhido()) {
            (true, _) => "Mostrando...".to_string(),
            (_, Some(e)) => format!("Testar {} por 5 segundos", EFEITOS[e as usize].to_lowercase()),
            _ => "Nenhum efeito do ponteiro marcado".into(),
        };
        self.botoes(p, 38.0, &[(&teste, Acao::Testar, false)]);

        self.titulo(p, "Tempo", "O visor do passador mostra os minutos que faltam, e ele vibra no fim.");
        if v.alarme {
            let r = self.linha(p, "Tempo restante", "", 220.0);
            let s = v.segundos;
            let (meio, t) = (r.y + r.h / 2.0, format!("{}:{:02}", s / 60, s % 60));
            p.t.texto(&mut p.f.forte, &t, r.x + 118.0, meio + 8.0, 23.0, TEXTO, Lado::Direita);
            self.botao(p, ret(r.x + 134.0, meio - 17.0, 86.0, 34.0), "Parar", Acao::Tempo, false);
        } else {
            let r = self.linha(p, "Duração em minutos", "", 316.0);
            let y = r.y + r.h / 2.0 - 17.0;
            let mut x = r.x;
            for (texto, n) in [("–5", -5.0), ("–1", -1.0)] {
                self.botao(p, ret(x, y, 40.0, 34.0), texto, Acao::Somar(Medida::Minutos, n), false);
                x += 44.0;
            }
            let t = v.config.minutos.to_string();
            p.t.texto(&mut p.f.forte, &t, x + 22.0, y + 23.0, 17.0, TEXTO, Lado::Meio);
            x += 48.0;
            for (texto, n) in [("+1", 1.0), ("+5", 5.0)] {
                self.botao(p, ret(x, y, 40.0, 34.0), texto, Acao::Somar(Medida::Minutos, n), false);
                x += 44.0;
            }
            self.botao(p, ret(x + 6.0, y, r.x + r.w - x - 6.0, 34.0), "Iniciar", Acao::Tempo, true);
        }

        if v.simulando {
            self.titulo(p, "H100 simulado", "Faz o que os botões do aparelho fazem.");
            let b = Acao::Aparelho;
            self.botoes(p, 38.0, &[
                ("Segurar círculo", b(Botao::Segurar), false),
                ("Soltar", b(Botao::Soltar), false),
                ("Clique duplo", b(Botao::CliqueDuplo), false),
            ]);
            self.botoes(p, 38.0, &[
                ("Aumentar", b(Botao::Aumentar), false),
                ("Diminuir", b(Botao::Diminuir), false),
                ("Segurar cima", b(Botao::TelaPreta), false),
            ]);
        }

        let marcados: Vec<_> = APOIOS.into_iter().filter(|a| v.config.apoios & a.bit() != 0).collect();
        if marcados.is_empty() && !v.riscado {
            return;
        }
        self.titulo(p, "Efeitos de tela", "Para sair: botão direito do mouse ou segurar o botão de cima do passador.");
        let mut itens: Vec<_> =
            marcados.iter().map(|a| (a.nome(), Acao::Apoio(*a), v.apoio == Some(*a))).collect();
        if v.riscado {
            itens.push(("Limpar riscos", Acao::Limpar, false));
        }
        for linha in itens.chunks(2) {
            self.botoes(p, 38.0, linha);
        }
    }

    fn efeitos(&mut self, p: &mut Pagina) {
        let c = &p.v.config;
        let r = ret(p.x, p.y, p.w, 190.0);
        previa(p.t, r, c);
        p.y += 198.0;
        let escolhido = c.escolhido();
        let explica = escolhido.map_or("Marque ao menos um efeito para usar o botão do círculo.", |e| EXPLICA[e as usize]);
        self.titulo(p, "Efeitos do ponteiro", "Os marcados entram no clique duplo do círculo. Clique no nome para escolher e ajustar.");
        self.lista_do_ponteiro(p);
        self.titulo(p, escolhido.map_or("Nenhum marcado", |e| EFEITOS[e as usize]), explica);
        if escolhido.is_some_and(|e| e != CORTINA) {
            self.barra(p, "Tamanho", Medida::Tamanho, "");
        }
        match escolhido {
            Some(HOLOFOTE | FAIXA | CAIXA) => self.barra(p, "Escurecer em volta", Medida::Escuridao, ""),
            Some(LUPA) => self.barra(p, "Aproximação", Medida::Zoom, ""),
            _ => {}
        }
        if escolhido == Some(CAIXA) {
            self.chave(p, "Contorno da caixa", "", c.contorno, Acao::Contorno);
        }
        self.titulo(p, "Efeitos de tela", AJUDA_DOS_EFEITOS);
        for a in APOIOS {
            let texto = match a {
                Apoio::Marcar => "Grifa por cima do slide e fica até limpar",
                Apoio::Quadro => "Uma folha com grade leve para riscar",
                Apoio::Branca => "Como a tela preta, só que clara",
                Apoio::Contagem => "Um relógio grande para o intervalo",
                Apoio::Borrao => "Arraste para esconder um trecho da tela",
            };
            self.marcavel(p, a.nome(), texto, c.apoios & a.bit() != 0, Acao::MarcarApoio(a));
        }
        if c.apoios & Apoio::Contagem.bit() != 0 {
            self.barra(p, "Duração da pausa", Medida::Pausa, "");
        }
        self.titulo(p, "Para todos", "");
        self.cores(p);
        self.chave(p, "Mostrar a seta do mouse", "Durante o efeito", c.cursor, Acao::Cursor);
    }

    fn aparelho(&mut self, p: &mut Pagina) {
        let v = p.v;
        p.y -= 14.0;
        self.titulo(p, "Ajustes", "");
        self.barra(p, "Velocidade do ponteiro", Medida::Velocidade, "");
        self.chave(p, "Não esquecer o receptor", "Avisa se o passador ficar 20 segundos desligado e o receptor continuar no computador", v.config.antiperda, Acao::Antiperda);
        self.chave(p, "Abrir junto com o computador", "Fica em segundo plano", v.autostart, Acao::Autostart);
        let r = self.linha(p, "Fechar a janela não encerra", AJUDA_DE_FECHAR, 100.0);
        self.botao(p, ret(r.x, r.y + r.h / 2.0 - 17.0, r.w, 34.0), "Encerrar", Acao::Encerrar, false);
        self.titulo(p, "Botões do H100", "");
        for (titulo, texto) in BOTOES {
            self.linha(p, titulo, texto, 0.0);
        }
        self.titulo(p, "Sobre", &format!("Versão {VERSAO}. Aplicativo não oficial, sem vínculo com o fabricante do H100. Letras: Noto Sans, licença OFL 1.1."));
    }

    // Mouse e teclado

    fn em(&self, x: f32, y: f32, topo: f32) -> Option<&Area> {
        self.areas.iter().find(|a| a.r.contem(x, y) && a.fixa == (y < topo))
    }

    pub fn sobre_botao(&self, v: &Visao) -> bool {
        self.mouse.is_some_and(|(x, y)| self.em(x, y, self.topo(v)).is_some())
    }

    /// O mouse andou. Devolve a ação se estiver arrastando uma barra.
    pub fn mover(&mut self, ponto: Option<(f32, f32)>) -> Option<(Acao, f32)> {
        self.mouse = ponto;
        let (x, _) = ponto?;
        self.arrastar(x)
    }

    fn arrastar(&self, x: f32) -> Option<(Acao, f32)> {
        let (acao, r) = self.apertada?;
        let Acao::Barra(m) = acao else { return None };
        let (menor, maior, _) = m.limites();
        Some((acao, menor + (x - r.x - 10.0) / (r.w - 20.0) * (maior - menor)))
    }

    /// Apertou o botão do mouse. Falso: foi num lugar vazio do topo, que move a janela.
    pub fn apertar(&mut self, v: &Visao) -> (bool, Option<(Acao, f32)>) {
        self.foco = None;
        let Some((x, y)) = self.mouse else { return (true, None) };
        self.apertada = self.em(x, y, self.topo(v)).map(|a| (a.acao, a.r));
        (self.apertada.is_some() || y >= TOPO, self.arrastar(x))
    }

    pub fn soltar(&mut self, v: &Visao) -> Option<Acao> {
        let (acao, _) = self.apertada.take()?;
        let (x, y) = self.mouse?;
        let mesma = self.em(x, y, self.topo(v)).is_some_and(|a| a.acao == acao);
        (mesma && !matches!(acao, Acao::Barra(_))).then_some(acao)
    }

    pub fn rolar(&mut self, quanto: f32) {
        self.rolagem = (self.rolagem + quanto).clamp(0.0, (self.altura - self.vista).max(0.0));
    }

    pub fn trocar_aba(&mut self, aba: usize) {
        self.aba = aba;
        self.rolagem = 0.0;
        self.foco = None;
    }

    /// Uma tecla, pelo código do Linux. Devolve o que fazer.
    pub fn tecla(&mut self, codigo: u32, shift: bool, v: &Visao) -> Option<Acao> {
        const TAB: u32 = 15;
        const ACIONA: [u32; 3] = [28, 57, 96]; // Enter, espaço e Enter do teclado numérico
        const SETAS: [(u32, f32); 4] = [(105, -1.0), (108, -1.0), (106, 1.0), (103, 1.0)];
        let n = self.areas.len();
        if codigo == TAB && n > 0 {
            let i = match (self.foco, shift) {
                (None, false) => 0,
                (None, true) => n - 1,
                (Some(i), false) => (i + 1) % n,
                (Some(i), true) => (i + n - 1) % n,
            };
            self.foco = Some(i);
            let (r, topo) = (self.areas[i].r, self.topo(v));
            if !self.areas[i].fixa {
                // Rola até o item escolhido aparecer inteiro.
                let sobra = (r.y + r.h + 10.0 - topo - self.vista).max(0.0);
                let falta = (topo + 10.0 - r.y).max(0.0);
                self.rolar(sobra - falta);
            }
            return None;
        }
        let acao = self.areas.get(self.foco?)?.acao;
        if ACIONA.contains(&codigo) {
            return (!matches!(acao, Acao::Barra(_))).then_some(acao);
        }
        let (_, lado) = SETAS.into_iter().find(|s| s.0 == codigo)?;
        match acao {
            Acao::Barra(m) => Some(Acao::Somar(m, lado * m.limites().2)),
            _ => None,
        }
    }
}

/// Mostra num slide de mentira como o efeito vai ficar.
fn previa(t: &mut Tela, r: Ret, c: &Config) {
    let e = t.escala;
    let (w, h) = ((r.w * e) as usize, (r.h * e) as usize);
    let mut foto = Imagem { w, h, pontos: vec![opaca(0xFFFFFF); w * h] };
    let mut s = Tela::nova(&mut foto.pontos, w, h, e);
    let mut bloco = |cor, x: f32, y: f32, l: f32, a: f32| {
        s.caixa(ret(x * r.w, y * r.h, l * r.w, a * r.h), 0.0, opaca(cor));
    };
    bloco(0x1A5FB4, 0.07, 0.12, 0.42, 0.09);
    for (i, l) in [0.36, 0.31, 0.34, 0.22].into_iter().enumerate() {
        bloco(0x9A9996, 0.07, 0.34 + i as f32 * 0.13, l, 0.045);
    }
    for (i, a) in [0.25, 0.42, 0.33, 0.58].into_iter().enumerate() {
        bloco([0x62A0EA, 0x3584E4, 0x1C71D8, 0x1A5FB4][i], 0.58 + i as f32 * 0.09, 0.84 - a, 0.065, a);
    }
    let escala = r.h / 620.0;
    let (x, y) = (r.w * 0.70, r.h * 0.5);
    let tamanho = raio(c.tamanho) * escala;
    let mut camada = vec![0; w * h];
    let mut s = Tela::nova(&mut camada, w, h, e);
    if let Some(qual) = c.escolhido() {
        if qual == TINTA || qual == RASTRO {
            // Uma curva que termina no ponteiro.
            let em = |i: f32| (x - 110.0 + 5.5 * i, y - 34.0 * (i * 0.16).sin() * (1.0 - i / 20.0));
            let g = tinta::grossura(qual, c.tamanho) * escala.max(0.5);
            for i in 0..20 {
                let idade = if qual == RASTRO { 0.7 } else { 3.2 } * (1.0 - i as f32 / 20.0);
                s.risco(&tinta::viva(qual, em(i as f32), em(i as f32 + 1.0), idade, g, c.cor));
            }
        }
        if qual == DESFOQUE {
            efeito(&mut s, c, qual, Some((x, y)), tamanho, Some(&foto.desfocada()), escala);
        } else {
            efeito(&mut s, c, qual, Some((x, y)), tamanho, Some(&foto), escala);
        }
        if qual == ANEL {
            onda(&mut s, c.cor, (x, y), tamanho, 0.55);
        }
    }
    s.imagem_por_baixo(&foto);
    let pronta = Imagem { w, h, pontos: camada };
    t.colar(&pronta, r);
    t.borda(r, 0.0, 1.0, BORDA);
}
