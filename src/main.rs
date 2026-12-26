use h100_apresentador::app::{self, Pedido};
use h100_apresentador::{instalar, VERSAO};
use std::process::ExitCode;

const AJUDA: &str = "\
Apresentador H100

  (sem opções)        abre a janela
  --fundo             abre em segundo plano, sem janela
  --simular           usa um H100 simulado
  --fazer FUNÇÃO      aciona uma função, para usar em atalhos:
                      proximo, anterior, iniciar, sair, preta, tempo, testar, encerrar,
                      marcar, quadro, branca, contagem, borrao, limpar
  --instalar          instala na sua pasta pessoal e libera o receptor USB (pede senha)
  --liberar           só libera o receptor USB, sem instalar (pede senha)
  --remover           desfaz a instalação
  --sem-senha         com --instalar ou --remover: não mexe na permissão do receptor
  --version           mostra a versão";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let tem = |nome: &str| args.iter().any(|a| a == nome);
    if tem("--help") || tem("-h") {
        println!("{AJUDA}");
        return ExitCode::SUCCESS;
    }
    if tem("--version") {
        println!("h100-apresentador {VERSAO}");
        return ExitCode::SUCCESS;
    }
    let resultado = if tem("--instalar") || tem("--remover") {
        // Uma versão aberta continuaria respondendo ao receptor.
        app::avisar_aberto(&Pedido { fazer: Some("encerrar".into()), ..Pedido::default() });
        if tem("--instalar") {
            instalar::instalar(!tem("--sem-senha"))
        } else {
            instalar::remover(!tem("--sem-senha"))
        }
    } else if tem("--liberar") {
        instalar::liberar()
    } else {
        match Pedido::ler(&args) {
            Some(p) => app::rodar(p),
            None => {
                eprintln!("Não entendi as opções.\n\n{AJUDA}");
                return ExitCode::from(2);
            }
        }
    };
    match resultado {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("h100: {e}");
            ExitCode::FAILURE
        }
    }
}
