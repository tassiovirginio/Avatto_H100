//! Confere o AppImage pronto. Sem H100_APPIMAGE=/caminho não há o que conferir.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs, process};

fn rodar(programa: &Path, casa: &Path, opcoes: &[&str]) -> String {
    let s = Command::new(programa).args(opcoes).current_dir(casa).env_clear().env("HOME", casa)
        .env("PATH", env::var("PATH").unwrap()).env("XDG_RUNTIME_DIR", casa).output().unwrap();
    assert!(s.status.success(), "{opcoes:?}: {}", String::from_utf8_lossy(&s.stderr));
    String::from_utf8(s.stdout).unwrap()
}

#[test]
fn abre_traz_os_arquivos_e_instala() {
    let Some(original) = env::var_os("H100_APPIMAGE").map(PathBuf::from) else {
        return eprintln!("pulado: falta H100_APPIMAGE");
    };
    let casa = env::temp_dir().join(format!("h100 imagem {}", process::id())); // com espaço no nome
    fs::create_dir_all(&casa).unwrap();
    let imagem = casa.join("meu h100.AppImage");
    fs::copy(original, &imagem).unwrap();
    assert_eq!(&fs::read(&imagem).unwrap()[8..11], b"AI\x02", "marca de AppImage tipo 2");

    let versao = concat!("h100-apresentador ", env!("CARGO_PKG_VERSION"), "\n");
    assert_eq!(rodar(&imagem, &casa, &["--version"]), versao);
    assert_eq!(rodar(&imagem, &casa, &["--appimage-extract-and-run", "--version"]), versao, "sem FUSE");

    rodar(&imagem, &casa, &["--appimage-extract"]);
    let raiz = casa.join("squashfs-root");
    for f in ["AppRun", ".DirIcon", "io.h100.Apresentador.svg", "io.h100.Apresentador.desktop"] {
        assert!(raiz.join(f).is_file(), "falta {f}");
    }
    if let Ok(s) = Command::new("desktop-file-validate").arg(raiz.join("io.h100.Apresentador.desktop")).status() {
        assert!(s.success());
    }

    // Instalar deixa uma cópia que funciona sem o AppImage.
    rodar(&imagem, &casa, &["--instalar", "--sem-senha"]);
    fs::remove_file(&imagem).unwrap();
    let instalado = casa.join(".local/bin/h100-apresentador");
    assert_eq!(rodar(&instalado, &casa, &["--version"]), versao);
    rodar(&instalado, &casa, &["--remover", "--sem-senha"]);
    assert!(!instalado.exists());
    fs::remove_dir_all(casa).unwrap();
}
