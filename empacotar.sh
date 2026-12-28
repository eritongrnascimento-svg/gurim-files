#!/usr/bin/env bash
# Gera dist/gurim-files_VERSAO_amd64.deb só com as bibliotecas Rust dos pacotes do Ubuntu, sem rede.
# Precisa de: cargo, dpkg-dev, librust-gtk4-dev e os outros librust-*-dev citados no README.
set -euo pipefail
umask 022
cd "$(dirname "${BASH_SOURCE[0]}")"
nome=gurim-files
versao=$(sed -n 's/^Version: //p' empacotamento/control)
[[ $(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1) == "$(sed 's/~beta/-beta./' <<<"$versao")" ]] || { echo "versão do Cargo.toml diferente do pacote"; exit 1; }
[[ $(sed -n "1s/^$nome (\(.*\)) .*/\1/p" empacotamento/changelog) == "$versao" ]] || { echo "versão do changelog diferente do pacote"; exit 1; }
SOURCE_DATE_EPOCH=$(date -d "$(sed -n 's/^ -- .*>  //p' empacotamento/changelog | head -1)" +%s)
export SOURCE_DATE_EPOCH LC_ALL=C.UTF-8 CARGO_INCREMENTAL=0
# Sem caminhos desta máquina dentro do programa.
export RUSTFLAGS="--remap-path-prefix=$PWD=/fonte --remap-path-prefix=${CARGO_HOME:-${HOME:-/root}/.cargo}=/cargo -C link-arg=-Wl,-z,relro,-z,now"
cargo build --release --locked --offline --bin $nome --bin $nome-login
mkdir -p dist
p=$(mktemp -d "dist/.$nome.XXXXXX")
trap 'rm -rf -- "$p"' EXIT
install -Dm755 target/release/$nome "$p/usr/bin/$nome"
install -Dm755 target/release/$nome-login "$p/usr/libexec/$nome-login"
install -Dm644 dados/polkit/io.github.gurim.files.policy "$p/usr/share/polkit-1/actions/io.github.gurim.files.policy"
install -Dm644 dados/applications/io.github.gurim.Files.desktop "$p/usr/share/applications/io.github.gurim.Files.desktop"
install -Dm644 dados/apps/$nome.svg "$p/usr/share/icons/hicolor/scalable/apps/$nome.svg"
# Janela de abrir e salvar dos outros programas.
install -Dm644 dados/portal/gurim-files.portal "$p/usr/share/xdg-desktop-portal/portals/gurim-files.portal"
s=org.freedesktop.impl.portal.desktop.gurimfiles.service
install -Dm644 dados/portal/$s "$p/usr/share/dbus-1/services/$s"
install -Dm644 dados/portal/gurim-files-portal.service "$p/usr/lib/systemd/user/gurim-files-portal.service"
# “Mostrar na pasta” dos outros programas.
install -Dm644 -t "$p/usr/share/dbus-1/services" dados/portal/org.kde.dolphin.FileManager1.service
install -Dm644 -t "$p/usr/lib/systemd/user" dados/portal/gurim-files-gerente.service
# O fundo do login volta depois de uma troca de versão do sistema.
install -Dm644 -t "$p/usr/lib/systemd/system" dados/systemd/gurim-files-login.service
mkdir -p "$p/usr/lib/systemd/system/graphical.target.wants"
ln -s ../gurim-files-login.service "$p/usr/lib/systemd/system/graphical.target.wants/gurim-files-login.service"
install -Dm755 -t "$p/DEBIAN" empacotamento/preinst empacotamento/postinst empacotamento/prerm empacotamento/postrm
install -m644 empacotamento/triggers "$p/DEBIAN/triggers"
(cd dados/icones && find . -type f -print0) | while IFS= read -r -d '' a; do install -Dm644 "dados/icones/$a" "$p/usr/share/$nome/icones/$a"; done
d="$p/usr/share/doc/$nome"
install -Dm644 empacotamento/copyright "$d/copyright"
gzip -9n -c empacotamento/changelog > "$d/changelog.gz"
gzip -9n -c empacotamento/$nome.1 | install -Dm644 /dev/stdin "$p/usr/share/man/man1/$nome.1.gz"
# dpkg-shlibdeps exige um debian/control ao lado.
t="$p/t"; mkdir -p "$t/debian"; printf 'Source: %s\n\nPackage: %s\nArchitecture: any\n' $nome $nome > "$t/debian/control"
libs=$(cd "$t" && dpkg-shlibdeps -O "$OLDPWD/$p/usr/bin/$nome" "$OLDPWD/$p/usr/libexec/$nome-login" 2>/dev/null | sed -n 's/^shlibs:Depends=//p')
rm -r "$t"
[[ $libs == *libgtk-4-1* ]] || { echo "não achei as dependências do programa"; exit 1; }
mkdir -p "$p/DEBIAN"
tam=$(find "$p/usr" -type f -printf '%s\n' | awk '{s+=int(($1+1023)/1024)} END{print s}')
sed "s/@SHLIBS@/$libs/; /^Architecture:/a Installed-Size: $tam" empacotamento/control > "$p/DEBIAN/control"
(cd "$p" && find usr -type f -print0 | LC_ALL=C sort -z | xargs -0 md5sum) > "$p/DEBIAN/md5sums"
chmod 644 "$p/DEBIAN/"*; chmod 755 "$p/DEBIAN/preinst" "$p/DEBIAN/postinst" "$p/DEBIAN/prerm" "$p/DEBIAN/postrm"
chmod 755 "$p" "$p/DEBIAN"
find "$p" -exec touch -h -d "@$SOURCE_DATE_EPOCH" {} +
dpkg-deb --root-owner-group -Zxz --build "$p" "dist/${nome}_${versao}_amd64.deb" >/dev/null
sha256sum "dist/${nome}_${versao}_amd64.deb"
