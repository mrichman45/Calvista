# Maintainer: you
pkgname=calvista
pkgver=1.0.0
pkgrel=1
pkgdesc="Calendar app for Google, Outlook/Office 365, iCloud and CalDAV accounts"
arch=('x86_64')
license=('MIT')
depends=('gcc-libs' 'glibc' 'fontconfig' 'libxkbcommon' 'wayland' 'vulkan-icd-loader' 'xdg-desktop-portal')
optdepends=('kwallet: store passwords in KWallet' 'gnome-keyring: store passwords in GNOME Keyring')
makedepends=('cargo')
source=()

build() {
  cd "$startdir"
  if [ -f oauth.env ]; then set -a; . ./oauth.env; set +a; fi
  cargo build --release --locked
}

package() {
  cd "$startdir"
  install -Dm755 target/release/calvista "$pkgdir/usr/bin/calvista"
  install -Dm644 assets/calvista.desktop "$pkgdir/usr/share/applications/calvista.desktop"
  install -Dm644 assets/calvista.svg "$pkgdir/usr/share/icons/hicolor/scalable/apps/calvista.svg"
  for n in 16 22 24 32 48 64 128 256; do
    install -Dm644 "assets/icons/calvista-$n.png" "$pkgdir/usr/share/icons/hicolor/${n}x${n}/apps/calvista.png"
  done
  install -Dm644 plasmoid/metadata.json "$pkgdir/usr/share/plasma/plasmoids/com.calvista.agenda/metadata.json"
  install -Dm644 plasmoid/contents/ui/main.qml "$pkgdir/usr/share/plasma/plasmoids/com.calvista.agenda/contents/ui/main.qml"
  install -Dm644 plasmoid-notes/metadata.json "$pkgdir/usr/share/plasma/plasmoids/com.calvista.notes/metadata.json"
  install -Dm644 plasmoid-notes/contents/ui/main.qml "$pkgdir/usr/share/plasma/plasmoids/com.calvista.notes/contents/ui/main.qml"
  install -Dm644 plasmoid-note/metadata.json "$pkgdir/usr/share/plasma/plasmoids/com.calvista.note/metadata.json"
  install -Dm644 plasmoid-note/contents/ui/main.qml "$pkgdir/usr/share/plasma/plasmoids/com.calvista.note/contents/ui/main.qml"
  install -Dm644 plasmoid-note/contents/config/main.xml "$pkgdir/usr/share/plasma/plasmoids/com.calvista.note/contents/config/main.xml"
}
