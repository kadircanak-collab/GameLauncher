import { openUrl } from "@tauri-apps/plugin-opener";
import {
  AppWindow,
  ArrowDownToLine,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Download,
  ExternalLink,
  KeyRound,
  Lock,
  LogIn,
  Minimize2,
  Power,
  RefreshCw,
  RotateCcw,
  ShieldCheck,
  Sparkles,
  Trash2,
  Unlink,
} from "lucide-react";
import { useState } from "react";
import { formatBytes, formatRelativeDate } from "../lib/format";
import { api } from "../lib/tauri";
import { useLauncherStore } from "../stores/useLauncherStore";

export function SettingsView() {
  const {
    accounts,
    secretStatus,
    dismissedCount,
    windowSettings,
    isScanning,
    updateInfo,
    isCheckingUpdate,
    isInstallingUpdate,
    updateProgress,
    refreshAccounts,
    refreshGames,
    enrichAllMissing,
    restoreDismissedGames,
    updateWindowSettings,
    checkForUpdates,
    installUpdate,
    showToast,
  } = useLauncherStore();

  const [sgdbKey, setSgdbKey] = useState("");
  const [igdbId, setIgdbId] = useState("");
  const [igdbSecret, setIgdbSecret] = useState("");

  const [showSteamAdvanced, setShowSteamAdvanced] = useState(false);
  const [steamApiKey, setSteamApiKey] = useState("");
  const [itchApiKey, setItchApiKey] = useState("");
  const [busyProvider, setBusyProvider] = useState<string | null>(null);

  const steamAccount = accounts.find((a) => a.provider === "steam");
  const epicAccount = accounts.find((a) => a.provider === "epic");
  const gogAccount = accounts.find((a) => a.provider === "gog");
  const xboxAccount = accounts.find((a) => a.provider === "xbox");
  const eaAccount = accounts.find((a) => a.provider === "ea");
  const ubisoftAccount = accounts.find((a) => a.provider === "ubisoft");
  const battlenetAccount = accounts.find((a) => a.provider === "battlenet");
  const itchAccount = accounts.find((a) => a.provider === "itch");

  async function handleSteamOAuthLogin() {
    setBusyProvider("steam");
    try {
      const res = await api.loginSteamOpenId();
      await Promise.all([refreshAccounts(), refreshGames()]);
      showToast(
        "success",
        `Steam OpenID ile bağlandı: ${res.gamesFetched} oyun (${res.gamesAdded} yeni). Eksik veriler arka planda çekiliyor...`
      );
      enrichAllMissing(false);
    } catch (err) {
      showToast("error", String(err));
    } finally {
      setBusyProvider(null);
    }
  }

  async function handleSteamResync() {
    setBusyProvider("steam");
    try {
      const res = await api.connectSyncSteam(
        steamApiKey.trim() || undefined,
        steamAccount?.accountId
      );
      setSteamApiKey("");
      await Promise.all([refreshAccounts(), refreshGames()]);
      showToast(
        "success",
        `Steam senkronize edildi: ${res.gamesFetched} oyun (${res.gamesAdded} yeni).`
      );
      enrichAllMissing(false);
    } catch (err) {
      showToast("error", String(err));
    } finally {
      setBusyProvider(null);
    }
  }

  async function handleEpicOAuthLogin() {
    setBusyProvider("epic");
    try {
      const res = await api.loginEpicOAuth();
      await Promise.all([refreshAccounts(), refreshGames()]);
      showToast(
        "success",
        `Epic Games OAuth2 ile bağlandı: ${res.gamesFetched} oyun (${res.gamesAdded} yeni).`
      );
      enrichAllMissing(false);
    } catch (err) {
      showToast("error", String(err));
    } finally {
      setBusyProvider(null);
    }
  }

  async function handleEpicResync() {
    setBusyProvider("epic");
    try {
      const res = await api.connectSyncEpic();
      await Promise.all([refreshAccounts(), refreshGames()]);
      showToast(
        "success",
        `Epic Games senkronize edildi: ${res.gamesFetched} oyun (${res.gamesAdded} yeni).`
      );
      enrichAllMissing(false);
    } catch (err) {
      showToast("error", String(err));
    } finally {
      setBusyProvider(null);
    }
  }

  async function handleGogOAuthLogin() {
    setBusyProvider("gog");
    try {
      const res = await api.loginGogOAuth();
      await Promise.all([refreshAccounts(), refreshGames()]);
      showToast(
        "success",
        `GOG OAuth2 ile bağlandı: ${res.gamesFetched} oyun (${res.gamesAdded} yeni).`
      );
      enrichAllMissing(false);
    } catch (err) {
      showToast("error", String(err));
    } finally {
      setBusyProvider(null);
    }
  }

  async function handleGogResync() {
    setBusyProvider("gog");
    try {
      const res = await api.connectSyncGog();
      await Promise.all([refreshAccounts(), refreshGames()]);
      showToast(
        "success",
        `GOG senkronize edildi: ${res.gamesFetched} oyun (${res.gamesAdded} yeni).`
      );
      enrichAllMissing(false);
    } catch (err) {
      showToast("error", String(err));
    } finally {
      setBusyProvider(null);
    }
  }

  async function handleXboxOAuthLogin() {
    setBusyProvider("xbox");
    try {
      const res = await api.loginXboxOAuth();
      await Promise.all([refreshAccounts(), refreshGames()]);
      showToast(
        "success",
        `Xbox / Microsoft Store bağlandı: sahip olduğun ${res.gamesFetched} PC oyunu (${res.gamesAdded} yeni) senkronize edildi.`
      );
      enrichAllMissing(false);
    } catch (err) {
      showToast("error", String(err));
    } finally {
      setBusyProvider(null);
    }
  }

  async function handleXboxResync() {
    setBusyProvider("xbox");
    try {
      const res = await api.connectSyncXbox();
      await Promise.all([refreshAccounts(), refreshGames()]);
      showToast(
        "success",
        `Xbox senkronize edildi: sahip olduğun ${res.gamesFetched} PC oyunu (${res.gamesAdded} yeni).`
      );
      enrichAllMissing(false);
    } catch (err) {
      const msg = String(err);
      if (msg.includes("XBOX_REAUTH_REQUIRED")) {
        showToast(
          "info",
          "Yalnızca sahip olduğun Xbox oyunlarını çekmek için tek seferlik Microsoft girişi açılıyor..."
        );
        try {
          const res = await api.loginXboxOAuth();
          await Promise.all([refreshAccounts(), refreshGames()]);
          showToast(
            "success",
            `Xbox güncellendi: sahip olduğun ${res.gamesFetched} PC oyunu (${res.gamesAdded} yeni) senkronize edildi.`
          );
          enrichAllMissing(false);
        } catch (loginErr) {
          showToast("error", String(loginErr));
        }
      } else {
        showToast("error", msg);
      }
    } finally {
      setBusyProvider(null);
    }
  }

  async function handleEaOAuthLogin() {
    setBusyProvider("ea");
    try {
      const res = await api.loginEaOAuth();
      await Promise.all([refreshAccounts(), refreshGames()]);
      showToast(
        "success",
        `EA App bağlandı: ${res.gamesFetched} oyun (${res.gamesAdded} yeni).`
      );
      enrichAllMissing(false);
    } catch (err) {
      showToast("error", String(err));
    } finally {
      setBusyProvider(null);
    }
  }

  async function handleEaResync() {
    setBusyProvider("ea");
    try {
      const res = await api.connectSyncEa();
      await Promise.all([refreshAccounts(), refreshGames()]);
      showToast(
        "success",
        `EA App senkronize edildi: ${res.gamesFetched} oyun (${res.gamesAdded} yeni).`
      );
      enrichAllMissing(false);
    } catch (err) {
      showToast("error", String(err));
    } finally {
      setBusyProvider(null);
    }
  }

  async function handleUbisoftSync() {
    setBusyProvider("ubisoft");
    try {
      const res = await api.connectSyncUbisoft();
      await Promise.all([refreshAccounts(), refreshGames()]);
      showToast(
        "success",
        `Ubisoft Connect senkronize edildi: ${res.gamesFetched} oyun (${res.gamesAdded} yeni).`
      );
      enrichAllMissing(false);
    } catch (err) {
      showToast("error", String(err));
    } finally {
      setBusyProvider(null);
    }
  }

  async function handleBattlenetOAuthLogin() {
    setBusyProvider("battlenet");
    try {
      const res = await api.loginBattlenetOAuth();
      await Promise.all([refreshAccounts(), refreshGames()]);
      showToast(
        "success",
        `Battle.net bağlandı: ${res.gamesFetched} oyun (${res.gamesAdded} yeni).`
      );
      enrichAllMissing(false);
    } catch (err) {
      showToast("error", String(err));
    } finally {
      setBusyProvider(null);
    }
  }

  async function handleItchSync() {
    setBusyProvider("itch");
    try {
      const res = await api.connectSyncItch(itchApiKey.trim() || undefined);
      setItchApiKey("");
      await Promise.all([refreshAccounts(), refreshGames()]);
      showToast(
        "success",
        `itch.io senkronize edildi: ${res.gamesFetched} oyun (${res.gamesAdded} yeni).`
      );
      enrichAllMissing(false);
    } catch (err) {
      showToast("error", String(err));
    } finally {
      setBusyProvider(null);
    }
  }

  async function handleDisconnect(provider: string) {
    try {
      await api.disconnectAccount(provider);
      await Promise.all([refreshAccounts(), refreshGames()]);
      showToast("info", `${provider.toUpperCase()} bağlantısı ve şifreli jetonlar silindi.`);
    } catch (err) {
      showToast("error", String(err));
    }
  }

  async function handleSaveApiKeys(e: React.FormEvent) {
    e.preventDefault();
    const hasNewSgdb = sgdbKey.trim().length > 0;
    try {
      await api.saveApiKeys({
        steamgriddbApiKey: sgdbKey.trim() || undefined,
        igdbClientId: igdbId.trim() || undefined,
        igdbClientSecret: igdbSecret.trim() || undefined,
      });
      setSgdbKey("");
      setIgdbId("");
      setIgdbSecret("");
      await refreshAccounts();
      showToast(
        "success",
        "Anahtarlar Windows Credential Manager'a şifreli kaydedildi. Kapak, Splash Art, HLTB ve Metacritic verileri otomatik güncelleniyor..."
      );
      enrichAllMissing(hasNewSgdb);
    } catch (err) {
      showToast("error", String(err));
    }
  }

  return (
    <div className="h-full overflow-y-auto bg-[#0f1419] p-6 max-w-5xl space-y-6 animate-view-in">
      <div>
        <h1 className="text-lg font-bold text-[#e6edf5]">
          Güvenli Hesap Entegrasyonları & Ayarlar
        </h1>
        <p className="text-xs text-[#8ea3b8] mt-1">
          Playnite ve Heroic gibi resmi <strong className="text-[#e6edf5]">OpenID 2.0 / OAuth2</strong>{" "}
          giriş pencereleriyle bağlan; bilgisayarında yüklü olmayan tüm oyunların da kütüphanene
          eklensin.
        </p>
      </div>

      {/* Window & System Tray Behavior Settings Card */}
      <div className="bg-[#172029] border border-[#232f3d] rounded-lg p-5 space-y-4">
        <div className="flex items-center justify-between flex-wrap gap-2">
          <div className="flex items-center gap-2">
            <AppWindow className="w-4 h-4 text-[#3898db]" />
            <h2 className="text-sm font-bold text-[#e6edf5]">Pencere ve Sistem Tepsisi</h2>
          </div>
          <span className="text-[11px] text-[#5f7489]">Anında uygulanır ve kaydedilir</span>
        </div>

        {/* Close Button (X) Behavior */}
        <div className="space-y-2">
          <div className="text-xs font-semibold text-[#c4d3e2]">
            Kapatma (X) Düğmesine Basıldığında
          </div>
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <button
              type="button"
              onClick={() => updateWindowSettings({ closeAction: "tray" })}
              className={`text-left rounded-md p-3.5 border transition-all cursor-pointer flex items-start gap-3 ${
                windowSettings.closeAction === "tray"
                  ? "bg-[#122638] border-[#3898db] shadow-[0_0_0_1px_rgba(56,152,219,0.25)]"
                  : "bg-[#0c1015] border-[#202b38] hover:border-[#2e4054]"
              }`}
            >
              <ArrowDownToLine
                className={`w-4 h-4 mt-0.5 shrink-0 ${
                  windowSettings.closeAction === "tray" ? "text-[#4da8e8]" : "text-[#6f859b]"
                }`}
              />
              <div className="space-y-0.5 min-w-0">
                <div className="flex items-center gap-2">
                  <span className="text-xs font-semibold text-[#e6edf5]">
                    Sistem Tepsisine Gizle
                  </span>
                  {windowSettings.closeAction === "tray" && (
                    <span className="text-[10px] font-semibold px-1.5 py-0.5 rounded bg-[#3898db]/20 text-[#4da8e8]">
                      Aktif
                    </span>
                  )}
                </div>
                <p className="text-[11px] text-[#8ea3b8] leading-relaxed">
                  Pencere kapanır ama GameLauncher arka planda sistem tepsisinde çalışmaya devam
                  eder.
                </p>
              </div>
            </button>

            <button
              type="button"
              onClick={() => updateWindowSettings({ closeAction: "exit" })}
              className={`text-left rounded-md p-3.5 border transition-all cursor-pointer flex items-start gap-3 ${
                windowSettings.closeAction === "exit"
                  ? "bg-[#122638] border-[#3898db] shadow-[0_0_0_1px_rgba(56,152,219,0.25)]"
                  : "bg-[#0c1015] border-[#202b38] hover:border-[#2e4054]"
              }`}
            >
              <Power
                className={`w-4 h-4 mt-0.5 shrink-0 ${
                  windowSettings.closeAction === "exit" ? "text-[#4da8e8]" : "text-[#6f859b]"
                }`}
              />
              <div className="space-y-0.5 min-w-0">
                <div className="flex items-center gap-2">
                  <span className="text-xs font-semibold text-[#e6edf5]">
                    Uygulamayı Tamamen Kapat
                  </span>
                  {windowSettings.closeAction === "exit" && (
                    <span className="text-[10px] font-semibold px-1.5 py-0.5 rounded bg-[#3898db]/20 text-[#4da8e8]">
                      Aktif
                    </span>
                  )}
                </div>
                <p className="text-[11px] text-[#8ea3b8] leading-relaxed">
                  X düğmesine basıldığında GameLauncher ve arka plan süreci tamamen sonlandırılır.
                </p>
              </div>
            </button>
          </div>
        </div>

        {/* Minimize (_) Button Behavior */}
        <div className="bg-[#0c1015] border border-[#202b38] rounded-md p-3.5 flex items-center justify-between gap-4">
          <div className="flex items-start gap-3 min-w-0">
            <Minimize2
              className={`w-4 h-4 mt-0.5 shrink-0 ${
                windowSettings.minimizeToTray ? "text-[#4da8e8]" : "text-[#6f859b]"
              }`}
            />
            <div className="space-y-0.5">
              <div className="text-xs font-semibold text-[#e6edf5]">
                Küçültüldüğünde Sistem Tepsisine Gizle
              </div>
              <p className="text-[11px] text-[#8ea3b8] leading-relaxed">
                Açıkken pencereyi küçülttüğünde görev çubuğu yerine sistem tepsisine gizlenir.
                Tepsi simgesine tıklayarak anında geri açabilirsin.
              </p>
            </div>
          </div>

          <button
            type="button"
            role="switch"
            aria-checked={windowSettings.minimizeToTray}
            onClick={() =>
              updateWindowSettings({ minimizeToTray: !windowSettings.minimizeToTray })
            }
            className={`relative inline-flex h-6 w-11 shrink-0 items-center rounded-full border transition-colors cursor-pointer ${
              windowSettings.minimizeToTray
                ? "bg-[#3898db] border-[#4da8e8]"
                : "bg-[#1a2430] border-[#2a3b4e]"
            }`}
          >
            <span
              className={`inline-block h-4 w-4 transform rounded-full bg-white shadow transition-transform ${
                windowSettings.minimizeToTray ? "translate-x-5" : "translate-x-1"
              }`}
            />
          </button>
        </div>
      </div>

      {/* Hardened Security Architecture Banner */}
      <div className="bg-[#12201b] border border-[#234a3c] rounded-lg p-4 space-y-1.5">
        <div className="flex items-center gap-2 text-xs font-bold text-[#86efac]">
          <ShieldCheck className="w-4 h-4 text-[#4ade80]" />
          Sıfır Şifre & İzole OAuth Güvenlik Mimarisi
        </div>
        <ul className="text-[11.5px] text-[#b4dec8] space-y-1 pl-6 list-disc leading-relaxed">
          <li>
            Girişler doğrudan resmi <code className="text-[#e6edf5]">steamcommunity.com</code>,{" "}
            <code className="text-[#e6edf5]">epicgames.com</code>,{" "}
            <code className="text-[#e6edf5]">auth.gog.com</code>,{" "}
            <code className="text-[#e6edf5]">login.live.com</code>,{" "}
            <code className="text-[#e6edf5]">ea.com</code> ve{" "}
            <code className="text-[#e6edf5]">account.battle.net</code> sayfalarında, Tauri IPC
            erişimi olmayan <strong className="text-[#e6edf5]">gizli (incognito)</strong> pencerede
            yapılır.
          </li>
          <li>
            Şifren, Steam Guard veya 2FA kodların GameLauncher tarafından{" "}
            <strong className="text-[#e6edf5]">hiçbir zaman görülmez</strong>; giriş bittiğinde
            çerezler otomatik silinir.
          </li>
          <li>
            Yalnızca tek kullanımlık OAuth erişim jetonları ve API anahtarları{" "}
            <code className="text-[#86efac]">Windows Credential Manager (DPAPI)</code> kasasında
            şifrelenir; harici aracı sunucu yoktur.
          </li>
        </ul>
      </div>

      {/* 1-Click Official Account Integrations Grid */}
      <div className="grid grid-cols-1 lg:grid-cols-3 gap-4">
        {/* STEAM (OpenID 2.0) */}
        <div className="bg-[#172029] border border-[#232f3d] rounded-lg p-5 flex flex-col justify-between space-y-4">
          <div className="space-y-3">
            <div className="flex items-center justify-between">
              <h2 className="font-bold text-[#4da8e8] text-base">Steam</h2>
              {steamAccount && (
                <span className="text-[11px] text-[#84e652] flex items-center gap-1 font-medium">
                  <CheckCircle2 className="w-3.5 h-3.5" />
                  Bağlı
                </span>
              )}
            </div>

            {steamAccount ? (
              <div className="bg-[#0c1015] border border-[#202b38] rounded-md p-3 flex items-center gap-3">
                {steamAccount.avatarUrl && (
                  <img
                    src={steamAccount.avatarUrl}
                    alt={steamAccount.displayName}
                    className="w-9 h-9 rounded-full"
                  />
                )}
                <div className="min-w-0">
                  <div className="text-xs font-bold text-[#e6edf5] truncate">
                    {steamAccount.displayName}
                  </div>
                  <div className="text-[10.5px] text-[#5f7489]">
                    Son senkron: {formatRelativeDate(steamAccount.lastSyncedAt)}
                  </div>
                </div>
              </div>
            ) : (
              <p className="text-xs text-[#8ea3b8] leading-relaxed">
                Resmi <strong className="text-[#e6edf5]">Steam OpenID 2.0</strong> ile tek tıkla
                giriş yap. Şifre veya API anahtarı girmeden kütüphanen senkronize edilir.
              </p>
            )}

            {/* Optional advanced Steam API key */}
            <div>
              <button
                type="button"
                onClick={() => setShowSteamAdvanced((v) => !v)}
                className="text-[11px] text-[#5f7489] hover:text-[#8ea3b8] flex items-center gap-1 cursor-pointer"
              >
                {showSteamAdvanced ? (
                  <ChevronUp className="w-3.5 h-3.5" />
                ) : (
                  <ChevronDown className="w-3.5 h-3.5" />
                )}
                İsteğe bağlı: Web API anahtarı {secretStatus?.steamApiKey ? "(Kayıtlı)" : ""}
              </button>
              {showSteamAdvanced && (
                <div className="mt-2 space-y-1.5">
                  <input
                    type="password"
                    value={steamApiKey}
                    onChange={(e) => setSteamApiKey(e.target.value)}
                    placeholder="İsteğe bağlı Steam Web API Key"
                    className="w-full bg-[#0c1015] border border-[#202b38] rounded-md px-2.5 py-1.5 text-xs text-[#e6edf5] placeholder-[#5f7489] focus:outline-none focus:border-[#3898db]"
                  />
                  <button
                    type="button"
                    onClick={() => openUrl("https://steamcommunity.com/dev/apikey")}
                    className="text-[10.5px] text-[#3898db] hover:text-[#4da8e8] hover:underline inline-flex items-center gap-1 cursor-pointer"
                  >
                    steamcommunity.com/dev/apikey <ExternalLink className="w-3 h-3" />
                  </button>
                </div>
              )}
            </div>
          </div>

          <div className="flex gap-2 pt-2">
            {steamAccount ? (
              <>
                <button
                  disabled={busyProvider === "steam"}
                  onClick={handleSteamResync}
                  className="flex-1 py-2 rounded-md text-xs font-semibold steam-install-btn text-white flex items-center justify-center gap-1.5 active:scale-[0.98] cursor-pointer disabled:opacity-50"
                >
                  <RefreshCw
                    className={`w-3.5 h-3.5 ${busyProvider === "steam" ? "animate-spin" : ""}`}
                  />
                  Senkronize Et
                </button>
                <button
                  data-sound="remove"
                  onClick={() => handleDisconnect("steam")}
                  title="Bağlantıyı Kes"
                  className="p-2 rounded-md bg-[#131920] border border-[#232f3d] hover:bg-rose-950/60 hover:border-rose-500/40 text-[#8ea3b8] hover:text-rose-300 transition-colors cursor-pointer"
                >
                  <Unlink className="w-4 h-4" />
                </button>
              </>
            ) : (
              <button
                disabled={busyProvider === "steam"}
                onClick={handleSteamOAuthLogin}
                className="w-full py-2.5 rounded-md text-xs font-semibold steam-install-btn text-white flex items-center justify-center gap-2 active:scale-[0.98] cursor-pointer disabled:opacity-50"
              >
                <LogIn className="w-3.5 h-3.5" />
                {busyProvider === "steam" ? "Steam Girişi Bekleniyor..." : "Steam ile Güvenli Giriş"}
              </button>
            )}
          </div>
        </div>

        {/* EPIC GAMES (OAuth2) */}
        <div className="bg-[#172029] border border-[#232f3d] rounded-lg p-5 flex flex-col justify-between space-y-4">
          <div className="space-y-3">
            <div className="flex items-center justify-between">
              <h2 className="font-bold text-[#e6edf5] text-base">Epic Games</h2>
              {epicAccount && (
                <span className="text-[11px] text-[#84e652] flex items-center gap-1 font-medium">
                  <CheckCircle2 className="w-3.5 h-3.5" />
                  Bağlı
                </span>
              )}
            </div>

            {epicAccount ? (
              <div className="bg-[#0c1015] border border-[#202b38] rounded-md p-3">
                <div className="text-xs font-bold text-[#e6edf5]">{epicAccount.displayName}</div>
                <div className="text-[10.5px] text-[#5f7489]">
                  Son senkron: {formatRelativeDate(epicAccount.lastSyncedAt)}
                </div>
              </div>
            ) : (
              <p className="text-xs text-[#8ea3b8] leading-relaxed">
                Resmi <strong className="text-[#e6edf5]">Epic Games OAuth2</strong> penceresinden
                doğrudan giriş yap; kod kopyalamaya gerek kalmadan tüm Epic kütüphanen otomatik
                senkronize edilir.
              </p>
            )}
          </div>

          <div className="flex gap-2 pt-2">
            {epicAccount ? (
              <>
                <button
                  disabled={busyProvider === "epic"}
                  onClick={handleEpicResync}
                  className="flex-1 py-2 rounded-md text-xs font-semibold steam-install-btn text-white flex items-center justify-center gap-1.5 active:scale-[0.98] cursor-pointer disabled:opacity-50"
                >
                  <RefreshCw
                    className={`w-3.5 h-3.5 ${busyProvider === "epic" ? "animate-spin" : ""}`}
                  />
                  Senkronize Et
                </button>
                <button
                  data-sound="remove"
                  onClick={() => handleDisconnect("epic")}
                  title="Bağlantıyı Kes"
                  className="p-2 rounded-md bg-[#131920] border border-[#232f3d] hover:bg-rose-950/60 hover:border-rose-500/40 text-[#8ea3b8] hover:text-rose-300 transition-colors cursor-pointer"
                >
                  <Unlink className="w-4 h-4" />
                </button>
              </>
            ) : (
              <button
                disabled={busyProvider === "epic"}
                onClick={handleEpicOAuthLogin}
                className="w-full py-2.5 rounded-md text-xs font-semibold bg-[#202b38] hover:bg-[#2a3849] border border-[#324357] text-[#e6edf5] flex items-center justify-center gap-2 active:scale-[0.98] cursor-pointer disabled:opacity-50"
              >
                <LogIn className="w-3.5 h-3.5" />
                {busyProvider === "epic" ? "Epic Girişi Bekleniyor..." : "Epic ile Güvenli Giriş"}
              </button>
            )}
          </div>
        </div>

        {/* GOG (OAuth2) */}
        <div className="bg-[#172029] border border-[#232f3d] rounded-lg p-5 flex flex-col justify-between space-y-4">
          <div className="space-y-3">
            <div className="flex items-center justify-between">
              <h2 className="font-bold text-[#d8a6ff] text-base">GOG</h2>
              {gogAccount && (
                <span className="text-[11px] text-[#84e652] flex items-center gap-1 font-medium">
                  <CheckCircle2 className="w-3.5 h-3.5" />
                  Bağlı
                </span>
              )}
            </div>

            {gogAccount ? (
              <div className="bg-[#0c1015] border border-[#202b38] rounded-md p-3">
                <div className="text-xs font-bold text-[#e6edf5]">{gogAccount.displayName}</div>
                <div className="text-[10.5px] text-[#5f7489]">
                  Son senkron: {formatRelativeDate(gogAccount.lastSyncedAt)}
                </div>
              </div>
            ) : (
              <p className="text-xs text-[#8ea3b8] leading-relaxed">
                Resmi <strong className="text-[#e6edf5]">GOG OAuth2</strong> penceresinde oturum aç;
                GOG Galaxy&apos;deki tüm DRM-free oyunların otomatik olarak kütüphanene çekilir.
              </p>
            )}
          </div>

          <div className="flex gap-2 pt-2">
            {gogAccount ? (
              <>
                <button
                  disabled={busyProvider === "gog"}
                  onClick={handleGogResync}
                  className="flex-1 py-2 rounded-md text-xs font-semibold steam-install-btn text-white flex items-center justify-center gap-1.5 active:scale-[0.98] cursor-pointer disabled:opacity-50"
                >
                  <RefreshCw
                    className={`w-3.5 h-3.5 ${busyProvider === "gog" ? "animate-spin" : ""}`}
                  />
                  Senkronize Et
                </button>
                <button
                  data-sound="remove"
                  onClick={() => handleDisconnect("gog")}
                  title="Bağlantıyı Kes"
                  className="p-2 rounded-md bg-[#131920] border border-[#232f3d] hover:bg-rose-950/60 hover:border-rose-500/40 text-[#8ea3b8] hover:text-rose-300 transition-colors cursor-pointer"
                >
                  <Unlink className="w-4 h-4" />
                </button>
              </>
            ) : (
              <button
                disabled={busyProvider === "gog"}
                onClick={handleGogOAuthLogin}
                className="w-full py-2.5 rounded-md text-xs font-semibold bg-[#3f1c59] hover:bg-[#4f2470] border border-[#8e44c9]/40 text-white flex items-center justify-center gap-2 active:scale-[0.98] cursor-pointer disabled:opacity-50"
              >
                <LogIn className="w-3.5 h-3.5" />
                {busyProvider === "gog" ? "GOG Girişi Bekleniyor..." : "GOG ile Güvenli Giriş"}
              </button>
            )}
          </div>
        </div>

        {/* XBOX / MICROSOFT STORE (OAuth2 + XSTS + Playtime) */}
        <div className="bg-[#172029] border border-[#232f3d] rounded-lg p-5 flex flex-col justify-between space-y-4">
          <div className="space-y-3">
            <div className="flex items-center justify-between">
              <h2 className="font-bold text-[#6ee787] text-base">Xbox / Game Pass</h2>
              {xboxAccount && (
                <span className="text-[11px] text-[#84e652] flex items-center gap-1 font-medium">
                  <CheckCircle2 className="w-3.5 h-3.5" />
                  Bağlı
                </span>
              )}
            </div>

            {xboxAccount ? (
              <div className="bg-[#0c1015] border border-[#202b38] rounded-md p-3">
                <div className="text-xs font-bold text-[#e6edf5]">{xboxAccount.displayName}</div>
                <div className="text-[10.5px] text-[#5f7489]">
                  Son senkron: {formatRelativeDate(xboxAccount.lastSyncedAt)}
                </div>
              </div>
            ) : (
              <p className="text-xs text-[#8ea3b8] leading-relaxed">
                Resmi <strong className="text-[#e6edf5]">Microsoft Store Collections</strong> ile
                bağlan; eski Game Pass geçmişi değil yalnızca{" "}
                <strong className="text-[#e6edf5]">kalıcı olarak sahip olduğun</strong> PC oyunları
                ve oynama sürelerin çekilir.
              </p>
            )}
          </div>

          <div className="flex gap-2 pt-2">
            {xboxAccount ? (
              <>
                <button
                  disabled={busyProvider === "xbox"}
                  onClick={handleXboxResync}
                  className="flex-1 py-2 rounded-md text-xs font-semibold steam-install-btn text-white flex items-center justify-center gap-1.5 active:scale-[0.98] cursor-pointer disabled:opacity-50"
                >
                  <RefreshCw
                    className={`w-3.5 h-3.5 ${busyProvider === "xbox" ? "animate-spin" : ""}`}
                  />
                  Senkronize Et
                </button>
                <button
                  data-sound="remove"
                  onClick={() => handleDisconnect("xbox")}
                  title="Bağlantıyı Kes"
                  className="p-2 rounded-md bg-[#131920] border border-[#232f3d] hover:bg-rose-950/60 hover:border-rose-500/40 text-[#8ea3b8] hover:text-rose-300 transition-colors cursor-pointer"
                >
                  <Unlink className="w-4 h-4" />
                </button>
              </>
            ) : (
              <button
                disabled={busyProvider === "xbox"}
                onClick={handleXboxOAuthLogin}
                className="w-full py-2.5 rounded-md text-xs font-semibold bg-[#134723] hover:bg-[#195c2e] border border-[#22c55e]/40 text-white flex items-center justify-center gap-2 active:scale-[0.98] cursor-pointer disabled:opacity-50"
              >
                <LogIn className="w-3.5 h-3.5" />
                {busyProvider === "xbox" ? "Xbox Girişi Bekleniyor..." : "Xbox ile Güvenli Giriş"}
              </button>
            )}
          </div>
        </div>

        {/* EA APP (OAuth2 + Juno GraphQL) */}
        <div className="bg-[#172029] border border-[#232f3d] rounded-lg p-5 flex flex-col justify-between space-y-4">
          <div className="space-y-3">
            <div className="flex items-center justify-between">
              <h2 className="font-bold text-[#ff9c7a] text-base">EA App</h2>
              {eaAccount && (
                <span className="text-[11px] text-[#84e652] flex items-center gap-1 font-medium">
                  <CheckCircle2 className="w-3.5 h-3.5" />
                  Bağlı
                </span>
              )}
            </div>

            {eaAccount ? (
              <div className="bg-[#0c1015] border border-[#202b38] rounded-md p-3">
                <div className="text-xs font-bold text-[#e6edf5]">{eaAccount.displayName}</div>
                <div className="text-[10.5px] text-[#5f7489]">
                  Son senkron: {formatRelativeDate(eaAccount.lastSyncedAt)}
                </div>
              </div>
            ) : (
              <p className="text-xs text-[#8ea3b8] leading-relaxed">
                Resmi <strong className="text-[#e6edf5]">EA OAuth2</strong> penceresinde oturum aç;
                EA App / EA Play kütüphanendeki tüm PC oyunların ve oynama sürelerin senkronize
                edilir.
              </p>
            )}
          </div>

          <div className="flex gap-2 pt-2">
            {eaAccount ? (
              <>
                <button
                  disabled={busyProvider === "ea"}
                  onClick={handleEaResync}
                  className="flex-1 py-2 rounded-md text-xs font-semibold steam-install-btn text-white flex items-center justify-center gap-1.5 active:scale-[0.98] cursor-pointer disabled:opacity-50"
                >
                  <RefreshCw
                    className={`w-3.5 h-3.5 ${busyProvider === "ea" ? "animate-spin" : ""}`}
                  />
                  Senkronize Et
                </button>
                <button
                  disabled={busyProvider === "ea"}
                  onClick={handleEaOAuthLogin}
                  title="Yeniden Giriş Yap"
                  className="px-2.5 py-2 rounded-md bg-[#131920] border border-[#232f3d] hover:bg-[#1e2a38] text-[#8ea3b8] hover:text-[#e6edf5] text-xs cursor-pointer"
                >
                  <LogIn className="w-3.5 h-3.5" />
                </button>
                <button
                  data-sound="remove"
                  onClick={() => handleDisconnect("ea")}
                  title="Bağlantıyı Kes"
                  className="p-2 rounded-md bg-[#131920] border border-[#232f3d] hover:bg-rose-950/60 hover:border-rose-500/40 text-[#8ea3b8] hover:text-rose-300 transition-colors cursor-pointer"
                >
                  <Unlink className="w-4 h-4" />
                </button>
              </>
            ) : (
              <button
                disabled={busyProvider === "ea"}
                onClick={handleEaOAuthLogin}
                className="w-full py-2.5 rounded-md text-xs font-semibold bg-[#592317] hover:bg-[#6e2b1c] border border-[#ff6b4a]/40 text-white flex items-center justify-center gap-2 active:scale-[0.98] cursor-pointer disabled:opacity-50"
              >
                <LogIn className="w-3.5 h-3.5" />
                {busyProvider === "ea" ? "EA Girişi Bekleniyor..." : "EA ile Güvenli Giriş"}
              </button>
            )}
          </div>
        </div>

        {/* UBISOFT CONNECT (Playnite Local Client Sync — Zero Password!) */}
        <div className="bg-[#172029] border border-[#232f3d] rounded-lg p-5 flex flex-col justify-between space-y-4">
          <div className="space-y-3">
            <div className="flex items-center justify-between">
              <h2 className="font-bold text-[#8ab4ff] text-base">Ubisoft Connect</h2>
              {ubisoftAccount && (
                <span className="text-[11px] text-[#84e652] flex items-center gap-1 font-medium">
                  <CheckCircle2 className="w-3.5 h-3.5" />
                  Bağlı
                </span>
              )}
            </div>

            {ubisoftAccount ? (
              <div className="bg-[#0c1015] border border-[#202b38] rounded-md p-3">
                <div className="text-xs font-bold text-[#e6edf5]">{ubisoftAccount.displayName}</div>
                <div className="text-[10.5px] text-[#5f7489]">
                  Son senkron: {formatRelativeDate(ubisoftAccount.lastSyncedAt)}
                </div>
              </div>
            ) : (
              <p className="text-xs text-[#8ea3b8] leading-relaxed">
                Playnite yöntemiyle <strong className="text-[#e6edf5]">şifre veya CAPTCHA olmadan</strong>{" "}
                Ubisoft Connect istemcisindeki tüm sahip olduğun oyunları (yüklü + yüklü olmayan)
                anında çeker.
              </p>
            )}
          </div>

          <div className="flex gap-2 pt-2">
            {ubisoftAccount ? (
              <>
                <button
                  disabled={busyProvider === "ubisoft"}
                  onClick={handleUbisoftSync}
                  className="flex-1 py-2 rounded-md text-xs font-semibold steam-install-btn text-white flex items-center justify-center gap-1.5 active:scale-[0.98] cursor-pointer disabled:opacity-50"
                >
                  <RefreshCw
                    className={`w-3.5 h-3.5 ${busyProvider === "ubisoft" ? "animate-spin" : ""}`}
                  />
                  Senkronize Et
                </button>
                <button
                  data-sound="remove"
                  onClick={() => handleDisconnect("ubisoft")}
                  title="Bağlantıyı Kes"
                  className="p-2 rounded-md bg-[#131920] border border-[#232f3d] hover:bg-rose-950/60 hover:border-rose-500/40 text-[#8ea3b8] hover:text-rose-300 transition-colors cursor-pointer"
                >
                  <Unlink className="w-4 h-4" />
                </button>
              </>
            ) : (
              <button
                disabled={busyProvider === "ubisoft"}
                onClick={handleUbisoftSync}
                className="w-full py-2.5 rounded-md text-xs font-semibold bg-[#182d5c] hover:bg-[#1f3b78] border border-[#4f80ff]/40 text-white flex items-center justify-center gap-2 active:scale-[0.98] cursor-pointer disabled:opacity-50"
              >
                <RefreshCw
                  className={`w-3.5 h-3.5 ${busyProvider === "ubisoft" ? "animate-spin" : ""}`}
                />
                {busyProvider === "ubisoft" ? "Ubisoft Okunuyor..." : "Ubisoft Kütüphanesini Çek"}
              </button>
            )}
          </div>
        </div>

        {/* BLIZZARD BATTLE.NET (WebView2 Account API) */}
        <div className="bg-[#172029] border border-[#232f3d] rounded-lg p-5 flex flex-col justify-between space-y-4">
          <div className="space-y-3">
            <div className="flex items-center justify-between">
              <h2 className="font-bold text-[#5ec8ff] text-base">Battle.net</h2>
              {battlenetAccount && (
                <span className="text-[11px] text-[#84e652] flex items-center gap-1 font-medium">
                  <CheckCircle2 className="w-3.5 h-3.5" />
                  Bağlı
                </span>
              )}
            </div>

            {battlenetAccount ? (
              <div className="bg-[#0c1015] border border-[#202b38] rounded-md p-3">
                <div className="text-xs font-bold text-[#e6edf5]">
                  {battlenetAccount.displayName}
                </div>
                <div className="text-[10.5px] text-[#5f7489]">
                  Son senkron: {formatRelativeDate(battlenetAccount.lastSyncedAt)}
                </div>
              </div>
            ) : (
              <p className="text-xs text-[#8ea3b8] leading-relaxed">
                Resmi <strong className="text-[#e6edf5]">account.battle.net</strong> penceresinde
                giriş yap; Diablo, Warcraft, Overwatch, Call of Duty ve klasik Blizzard oyunların
                otomatik eklenir.
              </p>
            )}
          </div>

          <div className="flex gap-2 pt-2">
            {battlenetAccount ? (
              <>
                <button
                  disabled={busyProvider === "battlenet"}
                  onClick={handleBattlenetOAuthLogin}
                  className="flex-1 py-2 rounded-md text-xs font-semibold steam-install-btn text-white flex items-center justify-center gap-1.5 active:scale-[0.98] cursor-pointer disabled:opacity-50"
                >
                  <RefreshCw
                    className={`w-3.5 h-3.5 ${busyProvider === "battlenet" ? "animate-spin" : ""}`}
                  />
                  Yeniden Senkronize Et
                </button>
                <button
                  data-sound="remove"
                  onClick={() => handleDisconnect("battlenet")}
                  title="Bağlantıyı Kes"
                  className="p-2 rounded-md bg-[#131920] border border-[#232f3d] hover:bg-rose-950/60 hover:border-rose-500/40 text-[#8ea3b8] hover:text-rose-300 transition-colors cursor-pointer"
                >
                  <Unlink className="w-4 h-4" />
                </button>
              </>
            ) : (
              <button
                disabled={busyProvider === "battlenet"}
                onClick={handleBattlenetOAuthLogin}
                className="w-full py-2.5 rounded-md text-xs font-semibold bg-[#0e345c] hover:bg-[#13467a] border border-[#00aeff]/40 text-white flex items-center justify-center gap-2 active:scale-[0.98] cursor-pointer disabled:opacity-50"
              >
                <LogIn className="w-3.5 h-3.5" />
                {busyProvider === "battlenet"
                  ? "Battle.net Girişi Bekleniyor..."
                  : "Battle.net ile Güvenli Giriş"}
              </button>
            )}
          </div>
        </div>

        {/* ITCH.IO (Official API Key) */}
        <div className="bg-[#172029] border border-[#232f3d] rounded-lg p-5 flex flex-col justify-between space-y-4">
          <div className="space-y-3">
            <div className="flex items-center justify-between">
              <h2 className="font-bold text-[#ff8ca4] text-base">itch.io</h2>
              {itchAccount && (
                <span className="text-[11px] text-[#84e652] flex items-center gap-1 font-medium">
                  <CheckCircle2 className="w-3.5 h-3.5" />
                  Bağlı
                </span>
              )}
            </div>

            {itchAccount ? (
              <div className="bg-[#0c1015] border border-[#202b38] rounded-md p-3">
                <div className="text-xs font-bold text-[#e6edf5]">{itchAccount.displayName}</div>
                <div className="text-[10.5px] text-[#5f7489]">
                  Son senkron: {formatRelativeDate(itchAccount.lastSyncedAt)}
                </div>
              </div>
            ) : (
              <p className="text-xs text-[#8ea3b8] leading-relaxed">
                Resmi <strong className="text-[#e6edf5]">itch.io API</strong> ile satın aldığın tüm
                bağımsız oyunları kapak görselleriyle birlikte senkronize et.
              </p>
            )}

            <div className="space-y-1.5">
              <input
                type="password"
                value={itchApiKey}
                onChange={(e) => setItchApiKey(e.target.value)}
                placeholder={
                  secretStatus?.itchConnected
                    ? "•••••••• (Kayıtlı — değiştirmek için yaz)"
                    : "itch.io API Key yapıştır"
                }
                className="w-full bg-[#0c1015] border border-[#202b38] rounded-md px-2.5 py-1.5 text-xs text-[#e6edf5] placeholder-[#5f7489] focus:outline-none focus:border-[#fa5c5c]"
              />
              <button
                type="button"
                onClick={() => openUrl("https://itch.io/user/settings/api-keys")}
                className="text-[10.5px] text-[#ff8ca4] hover:underline inline-flex items-center gap-1 cursor-pointer"
              >
                itch.io/user/settings/api-keys <ExternalLink className="w-3 h-3" />
              </button>
            </div>
          </div>

          <div className="flex gap-2 pt-2">
            {itchAccount ? (
              <>
                <button
                  disabled={busyProvider === "itch"}
                  onClick={handleItchSync}
                  className="flex-1 py-2 rounded-md text-xs font-semibold steam-install-btn text-white flex items-center justify-center gap-1.5 active:scale-[0.98] cursor-pointer disabled:opacity-50"
                >
                  <RefreshCw
                    className={`w-3.5 h-3.5 ${busyProvider === "itch" ? "animate-spin" : ""}`}
                  />
                  Senkronize Et
                </button>
                <button
                  data-sound="remove"
                  onClick={() => handleDisconnect("itch")}
                  title="Bağlantıyı Kes"
                  className="p-2 rounded-md bg-[#131920] border border-[#232f3d] hover:bg-rose-950/60 hover:border-rose-500/40 text-[#8ea3b8] hover:text-rose-300 transition-colors cursor-pointer"
                >
                  <Unlink className="w-4 h-4" />
                </button>
              </>
            ) : (
              <button
                disabled={busyProvider === "itch" || (!itchApiKey.trim() && !secretStatus?.itchConnected)}
                onClick={handleItchSync}
                className="w-full py-2.5 rounded-md text-xs font-semibold bg-[#591d2e] hover:bg-[#70243a] border border-[#fa5c5c]/40 text-white flex items-center justify-center gap-2 active:scale-[0.98] cursor-pointer disabled:opacity-50"
              >
                <LogIn className="w-3.5 h-3.5" />
                {busyProvider === "itch" ? "itch.io Senkronize Ediliyor..." : "itch.io Bağla & Çek"}
              </button>
            )}
          </div>
        </div>
      </div>

      {/* SteamGridDB & IGDB Metadata Keys */}
      <form
        onSubmit={handleSaveApiKeys}
        className="bg-[#172029] border border-[#232f3d] rounded-lg p-5 space-y-4"
      >
        <div className="flex items-center justify-between flex-wrap gap-2">
          <div className="flex items-center gap-2">
            <KeyRound className="w-4 h-4 text-[#3898db]" />
            <h2 className="text-sm font-bold text-[#e6edf5]">
              SteamGridDB (Cover & Splash Art) ve IGDB Anahtarları
            </h2>
          </div>
          <span className="text-[11px] text-[#5f7489] flex items-center gap-1">
            <Lock className="w-3 h-3 text-[#4ade80]" />
            Windows DPAPI Şifreli
          </span>
        </div>
        <p className="text-xs text-[#8ea3b8]">
          HowLongToBeat (%100 saatler) ve Metacritic puanları her açılışta{" "}
          <strong className="text-[#e6edf5]">otomatik</strong> çekilir. SteamGridDB anahtarını
          kaydettiğin anda tüm oyunların (Riot, Xbox, Epic, Harici dahil) yüksek çözünürlüklü{" "}
          <strong className="text-[#e6edf5]">Cover Art, Splash Art ve Logo</strong> görselleri de
          otomatik indirilir.
        </p>

        <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
          <div>
            <label className="block text-xs text-[#8ea3b8] mb-1">
              SteamGridDB API Key{" "}
              {secretStatus?.steamgriddbApiKey && (
                <span className="text-[#84e652] font-semibold">(Kayıtlı)</span>
              )}
            </label>
            <input
              type="password"
              value={sgdbKey}
              onChange={(e) => setSgdbKey(e.target.value)}
              placeholder={
                secretStatus?.steamgriddbApiKey
                  ? "•••••••• (Değiştirmek için yapıştır)"
                  : "SteamGridDB API anahtarını yapıştır..."
              }
              className="w-full bg-[#0c1015] border border-[#202b38] rounded-md px-3 py-2 text-xs text-[#e6edf5] placeholder-[#5f7489] focus:outline-none focus:border-[#3898db]"
            />
            <button
              type="button"
              onClick={() => openUrl("https://www.steamgriddb.com/profile/preferences/api")}
              className="text-[11px] text-[#3898db] hover:text-[#4da8e8] hover:underline mt-1 inline-flex items-center gap-1 cursor-pointer"
            >
              SteamGridDB Anahtarı Al <ExternalLink className="w-3 h-3" />
            </button>
          </div>

          <div>
            <label className="block text-xs text-[#8ea3b8] mb-1">
              IGDB / Twitch Client ID (İsteğe Bağlı){" "}
              {secretStatus?.igdbClientId && <span className="text-[#84e652]">(Kayıtlı)</span>}
            </label>
            <input
              type="password"
              value={igdbId}
              onChange={(e) => setIgdbId(e.target.value)}
              placeholder="Twitch Client ID"
              className="w-full bg-[#0c1015] border border-[#202b38] rounded-md px-3 py-2 text-xs text-[#e6edf5] placeholder-[#5f7489] focus:outline-none focus:border-[#3898db]"
            />
          </div>

          <div>
            <label className="block text-xs text-[#8ea3b8] mb-1">
              IGDB / Twitch Client Secret (İsteğe Bağlı){" "}
              {secretStatus?.igdbClientSecret && <span className="text-[#84e652]">(Kayıtlı)</span>}
            </label>
            <input
              type="password"
              value={igdbSecret}
              onChange={(e) => setIgdbSecret(e.target.value)}
              placeholder="Twitch Client Secret"
              className="w-full bg-[#0c1015] border border-[#202b38] rounded-md px-3 py-2 text-xs text-[#e6edf5] placeholder-[#5f7489] focus:outline-none focus:border-[#3898db]"
            />
          </div>
        </div>

        <div className="flex justify-end">
          <button
            type="submit"
            className="px-5 py-2 rounded-md text-xs font-semibold steam-play-btn text-white flex items-center gap-1.5 active:scale-[0.98] cursor-pointer"
          >
            <Sparkles className="w-3.5 h-3.5" />
            Kaydet ve Görselleri Otomatik Çek
          </button>
        </div>
      </form>

      {/* App Auto-Update Card (GitHub Releases + SHA-256 Verification) */}
      <div className="bg-[#172029] border border-[#232f3d] rounded-lg p-5 space-y-3.5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="space-y-1">
            <div className="flex items-center gap-2">
              <Download className="w-4 h-4 text-[#3898db]" />
              <h2 className="text-sm font-bold text-[#e6edf5]">Uygulama Güncellemeleri</h2>
              <span className="px-2 py-0.5 rounded bg-[#0c1015] border border-[#202b38] text-[11px] font-mono text-[#8ea3b8]">
                v{updateInfo?.currentVersion ?? "0.2.17"}
              </span>
              {updateInfo?.updateAvailable && (
                <span className="px-2 py-0.5 rounded bg-[#5ba32b]/20 border border-[#5ba32b]/45 text-[11px] font-semibold text-[#9de66a]">
                  Yeni Sürüm: v{updateInfo.latestVersion}
                </span>
              )}
            </div>
            <p className="text-xs text-[#8ea3b8]">
              GitHub Releases üzerinden yeni sürümleri kontrol eder,{" "}
              <strong className="text-[#e6edf5]">SHA-256 doğrulaması</strong> yapıp uygulamayı
              kaldırmadan doğrudan yerinde günceller ve otomatik yeniden başlatır.
            </p>
          </div>

          <div className="flex items-center gap-2 shrink-0">
            <button
              type="button"
              disabled={isCheckingUpdate || isInstallingUpdate}
              onClick={() => checkForUpdates(false)}
              className="px-3.5 py-2 rounded-md text-xs font-semibold bg-[#131920] hover:bg-[#1e2a36] text-[#e6edf5] border border-[#2a3b4e] hover:border-[#3898db]/60 flex items-center gap-1.5 transition-all active:scale-[0.98] disabled:opacity-50 cursor-pointer"
            >
              <RefreshCw
                className={`w-3.5 h-3.5 text-[#3898db] ${isCheckingUpdate ? "animate-spin" : ""}`}
              />
              {isCheckingUpdate ? "Kontrol Ediliyor..." : "Güncellemeleri Kontrol Et"}
            </button>

            {updateInfo?.updateAvailable && (updateInfo.binaryUrl || updateInfo.installerUrl) && (
              <button
                type="button"
                disabled={isInstallingUpdate}
                onClick={() => installUpdate()}
                className="px-4 py-2 rounded-md text-xs font-semibold steam-play-btn text-white flex items-center gap-1.5 active:scale-[0.98] disabled:opacity-50 cursor-pointer"
              >
                <Download className="w-3.5 h-3.5" />
                {isInstallingUpdate
                  ? "Güncelleniyor..."
                  : `v${updateInfo.latestVersion} Güncelle ve Yeniden Başlat`}
              </button>
            )}
          </div>
        </div>

        {isInstallingUpdate && updateProgress && (
          <div className="bg-[#0c1015] border border-[#202b38] rounded-md p-3 space-y-2">
            <div className="flex items-center justify-between text-xs text-[#c4d3e2]">
              <span>
                {updateProgress.stage === "verifying"
                  ? "SHA-256 güvenlik doğrulaması yapılıyor..."
                  : updateProgress.stage === "applying"
                    ? "Yeni sürüm uygulanıyor, uygulama yeniden başlatılıyor..."
                    : updateProgress.stage === "launching"
                      ? "Doğrulandı! Sessiz güncelleme başlatılıyor..."
                      : `İndiriliyor (${formatBytes(updateProgress.downloadedBytes)} / ${formatBytes(updateProgress.totalBytes)})`}
              </span>
              <span className="font-mono font-semibold text-[#4da8e8]">
                %{updateProgress.percent}
              </span>
            </div>
            <div className="w-full h-1.5 rounded-full bg-[#172029] overflow-hidden">
              <div
                className="h-full bg-[#3898db] transition-all duration-200"
                style={{ width: `${updateProgress.percent}%` }}
              />
            </div>
          </div>
        )}

        {updateInfo?.updateAvailable && (
          <div className="bg-[#0c1015] border border-[#202b38] rounded-md p-3 flex flex-wrap items-center justify-between gap-2 text-xs text-[#8ea3b8]">
            <span>
              Boyut:{" "}
              <strong className="text-[#e6edf5]">
                {formatBytes(updateInfo.installerSizeBytes)}
              </strong>{" "}
              {updateInfo.checksumUrl ? "• SHA-256 doğrulamalı" : ""}
            </span>
            <button
              type="button"
              onClick={() => openUrl(updateInfo.releaseUrl)}
              className="text-[#3898db] hover:text-[#4da8e8] hover:underline inline-flex items-center gap-1 cursor-pointer"
            >
              Sürüm Notlarını GitHub&apos;da Gör <ExternalLink className="w-3 h-3" />
            </button>
          </div>
        )}
      </div>

      {/* Dismissed / Permanently Removed Games Card */}
      <div className="bg-[#172029] border border-[#232f3d] rounded-lg p-5 flex flex-wrap items-center justify-between gap-4">
        <div className="space-y-1 max-w-2xl">
          <div className="flex items-center gap-2">
            <Trash2 className="w-4 h-4 text-[#8ea3b8]" />
            <h2 className="text-sm font-bold text-[#e6edf5]">Kaldırılan Oyunlar</h2>
            <span className="px-2 py-0.5 rounded bg-[#0c1015] border border-[#202b38] text-[11px] font-semibold text-[#8ea3b8]">
              {dismissedCount} oyun gizli
            </span>
          </div>
          <p className="text-xs text-[#8ea3b8] leading-relaxed">
            Kütüphaneden veya yan listeden kaldırdığın oyunlar kalıcı olarak gizlenir ve sonraki
            otomatik taramalarda tekrar eklenmez. İstediğin zaman tümünü geri getirebilirsin.
          </p>
        </div>

        {dismissedCount > 0 && (
          <button
            type="button"
            disabled={isScanning}
            onClick={() => restoreDismissedGames()}
            className="px-4 py-2 rounded-md text-xs font-semibold bg-[#131920] hover:bg-[#1e2a36] text-[#e6edf5] border border-[#2a3b4e] hover:border-[#3898db]/60 flex items-center gap-2 transition-all active:scale-[0.98] disabled:opacity-50 cursor-pointer shrink-0"
          >
            <RotateCcw className={`w-3.5 h-3.5 text-[#3898db] ${isScanning ? "animate-spin" : ""}`} />
            Kaldırılan Oyunları Geri Getir
          </button>
        )}
      </div>
    </div>
  );
}
