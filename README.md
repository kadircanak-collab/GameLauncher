# GameLauncher

Windows 10/11 için **Tauri v2 (Rust) + React + TypeScript + SQLite** tabanlı, düşük RAM ve güç tüketimli, Steam Deep Dusk tasarımında yerel oyun kütüphanesi.

## Özellikler

- **Steam Deep Dusk Arayüzü:** Dar, kompakt ve daraltılabilir (`YÜKLÜ` / `YÜKLÜ DEĞİL`) sol oyun listesi, küçük kapak görselleri, koyu Splash Art vitrini, 2:3 kapak ızgarası, akıcı animasyonlar ve Opera GX tarzı tok tıklama + mekanik klavye sesleri.
- **Tüm Platformlar + Akıllı 3. Parti Tarayıcı:**
  - **Steam** (`libraryfolders.vdf` & `appmanifest_*.acf`)
  - **Epic Games** (Manifestler + `.egstore` + resmi **Epic Catalog Bulk API**)
  - **GOG** (Registry + GOG Galaxy yerel veritabanı)
  - **Xbox / Microsoft Store** (`XboxGames\*\Content\MicrosoftGame.config`)
  - **Riot Games** (`RiotClientInstalls.json` & `Metadata\*\*.product_settings.yaml`)
  - **Harici / 3. Parti Oyunlar:** Unity, Unreal, REDengine, Godot, CryEngine, RPG Maker, Ren'Py ve oyun SDK parmak izleriyle sadece oyunları bulur; normal Windows uygulamalarını eler.
- **Yüklü Olmayan Oyunlar & Sıfır Şifre Güvenliği:**
  - **Steam OpenID 2.0**, **Epic OAuth2** ve **GOG OAuth2** girişleri izole, gizli (`incognito`) ve Tauri IPC erişimi olmayan pencerelerde yapılır.
  - Şifreler ve 2FA kodları uygulama tarafından **hiçbir zaman görülmez**.
  - Tüm OAuth erişim jetonları ve API anahtarları yalnızca **Windows Credential Manager (DPAPI)** içinde şifrelenir (uzun JWT jetonları için otomatik parçalama destekli).
  - Sıkı **Content Security Policy (CSP)** ve yalnızca uygulamanın kendi görsel önbelleğine kısıtlı `assetProtocol` kapsamı.
  - Harici aracı sunucu veya telemetri yoktur; tüm veriler yalnızca yerel SQLite veritabanında (`%APPDATA%\GameLauncher`) tutulur.
- **Otomatik Metadata:**
  - **Cover Art, Splash Art & Logo:** Steam CDN, Epic Catalog, GOG ve isteğe bağlı **SteamGridDB API** (yerel önbellekli).
  - **HowLongToBeat:** Ana Hikaye, Ana + Ekstra ve **%100 Tamamlama** saatleri.
  - **Metacritic:** Eleştirmen puanı ve inceleme bağlantısı.
- **Kalıcı Kaldırma & Oynanma Süresi:**
  - İstenmeyen/yanlış oyunlar tek tıkla kalıcı olarak kaldırılır (`dismissed_games`) ve otomatik taramalarda geri gelmez (Ayarlar'dan istenirse geri yüklenebilir).
  - Hafif arka plan süreç izleyicisi ve sistem tepsisi (system tray) desteği.

## Kurulum (Son Kullanıcılar)

1. [Releases](../../releases) sayfasından **`GameLauncher_0.1.0_x64-setup.exe`** (yönetici izni gerektirmez) veya **`.msi`** dosyasını indirin.
2. İsteğe bağlı bütünlük doğrulaması için `SHA256SUMS.txt` ile hash kontrolü yapın:
   ```powershell
   Get-FileHash .\GameLauncher_0.1.0_x64-setup.exe -Algorithm SHA256
   ```

> **Windows SmartScreen / Akıllı Uygulama Denetimi Notu:** Açık kaynaklı ve yeni derlenmiş dijital imzasız kurulum dosyalarında Windows ilk çalıştırmada uyarı gösterebilir. Projeyi resmi kod imzasıyla dağıtmak için açık kaynak projelere ücretsiz sertifika sunan [SignPath Foundation](https://signpath.org/) veya Microsoft **Azure Trusted Signing** entegrasyonu önerilir.

## Kaynaktan Derleme

> **Gereksinimler:** Windows 10/11 (64-bit), Node.js LTS, Rust (`rustup`), Microsoft Visual Studio 2022 C++ Build Tools.

```powershell
# Bağımlılıkları kur
npm install

# Geliştirme modunda çalıştır
npm run tauri dev

# Üretim (Release) .exe, NSIS Setup ve MSI kurulum paketlerini derle
npm run tauri build

# Rust birim testlerini çalıştır
cargo test --manifest-path src-tauri/Cargo.toml
```

## Code Signing Policy & Privacy

Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

- Full Code Signing & Privacy Policy: [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md)
- Security Architecture & Vulnerability Reporting: [SECURITY.md](SECURITY.md)

## Lisans

[MIT](LICENSE)
