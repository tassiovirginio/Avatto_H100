// No Windows, um programa comum abriria um terminal junto com a janela.
#![cfg_attr(windows, windows_subsystem = "windows")]

use h100_apresentador::app::{self, Pedido};
use h100_apresentador::VERSAO;
use std::process::ExitCode;

macro_rules! ajuda {
    ($do_sistema:literal) => {
        concat!("\
Apresentador H100

  (sem opções)        abre a janela
  --fundo             abre em segundo plano, sem janela
  --simular           usa um H100 simulado
  --fazer FUNÇÃO      aciona uma função, para usar em atalhos:
                      proximo, anterior, iniciar, sair, preta, tempo, testar, encerrar,
                      marcar, quadro, branca, contagem, borrao, limpar
", $do_sistema, "  --version           mostra a versão")
    };
}

#[cfg(unix)]
const AJUDA: &str = ajuda!("  --instalar          instala na sua pasta pessoal e libera o receptor USB (pede senha)
  --liberar           só libera o receptor USB, sem instalar (pede senha)
  --remover           desfaz a instalação
  --sem-senha         com --instalar ou --remover: não mexe na permissão do receptor
");
#[cfg(windows)]
const AJUDA: &str = ajuda!("");

#[cfg(unix)]
fn dizer(texto: &str, erro: bool) {
    if erro { eprintln!("{texto}") } else { println!("{texto}") }
}
#[cfg(windows)]
use h100_apresentador::win::dizer;

/// Instalar e remover. None: não foi isso que a pessoa pediu.
#[cfg(unix)]
fn da_instalacao(tem: impl Fn(&str) -> bool) -> Option<std::io::Result<()>> {
    use h100_apresentador::instalar;
    if tem("--instalar") || tem("--remover") {
        // Uma versão aberta continuaria respondendo ao receptor.
        app::avisar_aberto(&Pedido { fazer: Some("encerrar".into()), ..Pedido::default() });
        return Some(match tem("--instalar") {
            true => instalar::instalar(!tem("--sem-senha")),
            false => instalar::remover(!tem("--sem-senha")),
        });
    }
    tem("--liberar").then(instalar::liberar)
}
#[cfg(windows)]
fn da_instalacao(_: impl Fn(&str) -> bool) -> Option<std::io::Result<()>> {
    None // basta abrir o arquivo
}

fn main() -> ExitCode {
    #[cfg(windows)]
    h100_apresentador::win::usar_o_terminal();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let tem = |nome: &str| args.iter().any(|a| a == nome);
    if tem("--help") || tem("-h") {
        dizer(AJUDA, false);
        return ExitCode::SUCCESS;
    }
    if tem("--version") {
        dizer(&format!("h100-apresentador {VERSAO}"), false);
        return ExitCode::SUCCESS;
    }
    let resultado = match (da_instalacao(tem), Pedido::ler(&args)) {
        (Some(r), _) => r,
        (None, Some(p)) => app::rodar(p),
        (None, None) => {
            dizer(&format!("Não entendi as opções.\n\n{AJUDA}"), true);
            return ExitCode::from(2);
        }
    };
    match resultado {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            dizer(&format!("h100: {e}"), true);
            ExitCode::FAILURE
        }
    }
}
