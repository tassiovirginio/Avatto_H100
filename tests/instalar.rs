//! Instala e remove numa pasta pessoal de mentira, sem pedir senha.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs, process};

const PROGRAMA: &str = env!("CARGO_BIN_EXE_h100-apresentador");

fn rodar(programa: &Path, casa: &Path, opcoes: &[&str]) -> process::Output {
    let s = Command::new(programa).args(opcoes).env_clear().env("HOME", casa)
        .env("PATH", env::var("PATH").unwrap()).env("XDG_RUNTIME_DIR", casa).output().unwrap();
    assert!(s.status.success(), "{}", String::from_utf8_lossy(&s.stderr));
    s
}

fn arquivos(pasta: &Path) -> Vec<PathBuf> {
    fs::read_dir(pasta).unwrap().flatten().flat_map(|e| match e.path() {
        p if p.is_dir() => arquivos(&p),
        p => vec![p],
    }).collect()
}

#[test]
fn instala_atualiza_e_remove() {
    let casa = env::temp_dir().join(format!("h100 casa {}", process::id())); // com espaço no nome
    let antiga = casa.join(".local/share/h100-apresentador");
    let preferencias = casa.join(".config/h100-apresentador/config.json");
    fs::create_dir_all(antiga.join("h100")).unwrap();
    fs::write(antiga.join("h100/protocolo.py"), "").unwrap();
    fs::create_dir_all(preferencias.parent().unwrap()).unwrap();
    fs::write(&preferencias, "{}").unwrap();

    rodar(Path::new(PROGRAMA), &casa, &["--instalar", "--sem-senha"]);
    let instalado = casa.join(".local/bin/h100-apresentador");
    assert!(!antiga.exists(), "a versão em Python sai");
    rodar(Path::new(PROGRAMA), &casa, &["--instalar", "--sem-senha"]);
    // Instalar a partir da própria cópia instalada não pode estragá-la.
    rodar(&instalado, &casa, &["--instalar", "--sem-senha"]);
    let versao = rodar(&instalado, &casa, &["--version"]).stdout;
    assert_eq!(String::from_utf8(versao).unwrap().trim(), concat!("h100-apresentador ", env!("CARGO_PKG_VERSION")));

    let atalho = casa.join(".local/share/applications/io.h100.Apresentador.desktop");
    let texto = fs::read_to_string(&atalho).unwrap();
    assert!(texto.contains(&format!("Exec=\"{}\"\n", instalado.display())), "{texto}");
    if let Ok(s) = Command::new("desktop-file-validate").arg(&atalho).status() {
        assert!(s.success());
    }

    rodar(&instalado, &casa, &["--remover", "--sem-senha"]);
    assert_eq!(arquivos(&casa), [preferencias]);
    fs::remove_dir_all(casa).unwrap();
}

#[test]
fn recusa_opcao_desconhecida_e_explica_sem_wayland() {
    let c = |a: &[&str]| Command::new(PROGRAMA).args(a).env_clear()
        .env("XDG_RUNTIME_DIR", "/nao/existe").output().unwrap();
    assert_eq!(c(&["--voar"]).status.code(), Some(2));
    assert_eq!(c(&["--fundo"]).status.code(), Some(1));
}
