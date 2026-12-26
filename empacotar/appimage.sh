#!/bin/sh
# Monta o AppImage: empacotar/appimage.sh PROGRAMA [PASTA_DE_SAIDA]
# RUNTIME=/caminho usa uma cópia já baixada da parte que abre o AppImage.
set -eu
programa=$(realpath "$1")
saida=$(realpath "${2:-.}")
aqui=$(dirname "$(realpath "$0")")
dados=$aqui/../dados
id=io.h100.Apresentador
versao=$("$programa" --version | cut -d' ' -f2)
url=https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
soma=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d

t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
if [ -n "${RUNTIME:-}" ]; then cp "$RUNTIME" "$t/runtime"; else curl -fsSL -o "$t/runtime" "$url"; fi
echo "$soma  $t/runtime" | sha256sum -c --quiet

r=$t/raiz
install -Dm755 "$programa" "$r/usr/bin/h100-apresentador"
install -Dm644 "$dados/$id.svg" "$r/usr/share/icons/hicolor/scalable/apps/$id.svg"
install -Dm644 "$dados/LICENCA-LETRAS.txt" "$r/usr/share/doc/h100-apresentador/LICENCA-LETRAS.txt"
mkdir -p "$r/usr/share/applications"
sed "s/@PROGRAMA@/h100-apresentador/; \$a X-AppImage-Version=$versao" "$dados/$id.desktop" \
    > "$r/usr/share/applications/$id.desktop"
ln -s "usr/share/applications/$id.desktop" "$r/$id.desktop"
ln -s "usr/share/icons/hicolor/scalable/apps/$id.svg" "$r/$id.svg"
ln -s "$id.svg" "$r/.DirIcon"
ln -s usr/bin/h100-apresentador "$r/AppRun"
chmod 755 "$r"

mksquashfs "$r" "$t/dados" -root-owned -noappend -comp zstd -Xcompression-level 19 \
    -mkfs-time 0 -all-time 0 -no-progress -quiet
arquivo=$saida/h100-apresentador-$versao-x86_64.AppImage
cat "$t/runtime" "$t/dados" > "$t/pronto"
chmod 755 "$t/pronto"
mv "$t/pronto" "$arquivo"
echo "$arquivo"
