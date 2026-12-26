#!/bin/sh
# Compila no Linux e monta o pacote do Windows: empacotar/windows.sh [PASTA_DE_SAIDA]
# Precisa do alvo x86_64-pc-windows-gnu do Rust, do MinGW-w64 e do Python 3.
set -eu
aqui=$(dirname "$(realpath "$0")")
saida=$(realpath "${1:-.}")
cd "$aqui/.."
alvo=x86_64-pc-windows-gnu
versao=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
numeros=$(echo "$versao" | tr . ,),0

t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
# O que o Explorador mostra: ícone, nome e versão.
cat > "$t/h100.rc" <<FIM
#pragma code_page(65001)
1 ICON "dados/h100-apresentador.ico"
1 24 "dados/h100-apresentador.manifest"
1 VERSIONINFO
FILEVERSION $numeros
PRODUCTVERSION $numeros
FILEOS 0x40004
FILETYPE 1
{
  BLOCK "StringFileInfo" {
    BLOCK "041604B0" {
      VALUE "FileDescription", "Apresentador H100"
      VALUE "ProductName", "Apresentador H100 (não oficial)"
      VALUE "OriginalFilename", "h100-apresentador.exe"
      VALUE "FileVersion", "$versao"
      VALUE "ProductVersion", "$versao"
    }
  }
  BLOCK "VarFileInfo" { VALUE "Translation", 0x416, 1200 }
}
FIM
x86_64-w64-mingw32-windres "$t/h100.rc" "$t/h100.o"
# Em outra pasta, para o endereço temporário do ícone não refazer a compilação comum.
CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-target}/pacote \
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="-C target-feature=+crt-static -C link-arg=$t/h100.o" \
    cargo build --release --quiet --target $alvo --bin h100-apresentador

python3 - "$saida/h100-apresentador-$versao-windows-x86_64.zip" \
    "${CARGO_TARGET_DIR:-target}/pacote/$alvo/release/h100-apresentador.exe" "$versao" <<'FIM'
import sys, zipfile
saida, programa, versao = sys.argv[1:]
with zipfile.ZipFile(saida, "w", zipfile.ZIP_DEFLATED) as z:
    pasta = f"h100-apresentador-{versao}/"
    z.write(programa, pasta + "h100-apresentador.exe")
    z.write("dados/LICENCA-LETRAS.txt", pasta + "LICENCA-LETRAS.txt")
    # O Bloco de Notas antigo só entende estas marcas de acento e de fim de linha.
    texto = open("dados/LEIA-ME-windows.txt", encoding="utf-8").read().replace("\n", "\r\n")
    z.writestr(pasta + "LEIA-ME.txt", texto.encode("utf-8-sig"), zipfile.ZIP_DEFLATED)
print(saida)
FIM
