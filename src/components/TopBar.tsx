import {
  ArrowDownWideNarrow,
  Download,
  Heart,
  Keyboard,
  LayoutGrid,
  Radar,
  RefreshCw,
  Settings,
  Sparkles,
  Volume2,
  VolumeX,
} from "lucide-react";
import { useLauncherStore } from "../stores/useLauncherStore";
import type { SortBy } from "../types/game";

export function TopBar() {
  const {
    games,
    activeTab,
    setActiveTab,
    selectGame,
    selectedGameId,
    installFilter,
    setInstallFilter,
    candidates,
    sortBy,
    setSortBy,
    isScanning,
    isEnriching,
    runScan,
    enrichAllMissing,
    soundEnabled,
    toggleSound,
    typingSoundEnabled,
    toggleTypingSound,
    updateInfo,
    setUpdateModalOpen,
  } = useLauncherStore();

  const favoritesCount = games.reduce((acc, g) => acc + (g.favorite ? 1 : 0), 0);
  const isFavoritesTab = activeTab === "library" && !selectedGameId && installFilter === "favorites";
  const isLibraryTab = activeTab === "library" && !isFavoritesTab;

  const tabClass = (active: boolean) =>
    `relative px-3 py-1.5 rounded-md text-xs font-semibold tracking-wide flex items-center gap-1.5 transition-all duration-200 spring-transition active:scale-[0.98] cursor-pointer whitespace-nowrap ${
      active
        ? "bg-[#1b2633] text-[#e6edf5] border border-[#2a3b4e]"
        : "text-[#8ea3b8] border border-transparent hover:text-[#e6edf5] hover:bg-[#172029]"
    }`;

  return (
    <header className="h-[50px] shrink-0 px-4 bg-[#121820] border-b border-[#1e2733] flex items-center justify-between gap-3 select-none">
      {/* Navigation tabs */}
      <nav className="flex items-center gap-1.5 shrink-0">
        <button
          onClick={() => {
            setActiveTab("library");
            selectGame(null);
            if (installFilter === "favorites") {
              setInstallFilter("all");
            }
          }}
          className={tabClass(isLibraryTab)}
        >
          <LayoutGrid
            className={`w-3.5 h-3.5 ${
              isLibraryTab ? "text-[#3898db]" : "text-[#5f7489]"
            }`}
          />
          <span>KÜTÜPHANE</span>
        </button>

        <button
          onClick={() => {
            setActiveTab("library");
            selectGame(null);
            setInstallFilter("favorites");
          }}
          className={tabClass(isFavoritesTab)}
        >
          <Heart
            className={`w-3.5 h-3.5 ${
              isFavoritesTab ? "text-rose-400 fill-rose-400" : "text-[#5f7489]"
            }`}
          />
          <span>FAVORİLER</span>
          {favoritesCount > 0 && (
            <span className="px-1.5 py-0.2 rounded-full text-[10px] font-bold bg-rose-500/25 text-rose-300 border border-rose-400/35">
              {favoritesCount}
            </span>
          )}
        </button>

        <button
          onClick={() => setActiveTab("scanner")}
          className={tabClass(activeTab === "scanner")}
        >
          <Radar
            className={`w-3.5 h-3.5 ${
              activeTab === "scanner" ? "text-[#3898db]" : "text-[#5f7489]"
            }`}
          />
          <span>TARAMA MERKEZİ</span>
          {candidates.length > 0 && (
            <span className="px-1.5 py-0.2 rounded-full text-[10px] font-bold bg-[#3898db] text-[#0b1016]">
              {candidates.length}
            </span>
          )}
        </button>

        <button
          onClick={() => setActiveTab("settings")}
          className={tabClass(activeTab === "settings")}
        >
          <Settings
            className={`w-3.5 h-3.5 ${
              activeTab === "settings" ? "text-[#3898db]" : "text-[#5f7489]"
            }`}
          />
          <span>AYARLAR</span>
        </button>
      </nav>

      {/* Right actions */}
      <div className="flex items-center gap-2 shrink-0">
        {updateInfo?.updateAvailable && (
          <button
            onClick={() => setUpdateModalOpen(true)}
            title={`Yeni sürüm mevcut: v${updateInfo.latestVersion} — Kaldırmadan tek tıkla güncelle`}
            className="px-2.5 py-1.5 rounded-md text-xs font-semibold bg-[#5ba32b]/20 hover:bg-[#5ba32b]/30 text-[#9de66a] border border-[#5ba32b]/50 flex items-center gap-1.5 transition-all active:scale-[0.97] cursor-pointer whitespace-nowrap"
          >
            <Download className="w-3.5 h-3.5" />
            <span>v{updateInfo.latestVersion} Güncelle</span>
          </button>
        )}

        {activeTab === "library" && !selectedGameId && (
          <div className="hidden md:flex items-center gap-1.5 bg-[#0c1015] border border-[#202b38] rounded-md px-2.5 py-1">
            <ArrowDownWideNarrow className="w-3.5 h-3.5 text-[#5f7489]" />
            <select
              value={sortBy}
              onChange={(e) => setSortBy(e.target.value as SortBy)}
              aria-label="Sıralama"
              className="bg-transparent text-xs text-[#d6e2ee] focus:outline-none cursor-pointer"
            >
              <option value="title" className="bg-[#131920] text-[#e6edf5]">
                İsme Göre (A-Z)
              </option>
              <option value="playtime" className="bg-[#131920] text-[#e6edf5]">
                Oynama Süresi
              </option>
              <option value="metacritic" className="bg-[#131920] text-[#e6edf5]">
                Metacritic Puanı
              </option>
              <option value="size" className="bg-[#131920] text-[#e6edf5]">
                Disk Boyutu
              </option>
              <option value="lastPlayed" className="bg-[#131920] text-[#e6edf5]">
                Son Oynanan
              </option>
            </select>
          </div>
        )}

        {/* Tactile Sound & Typing Sound Controls */}
        <div className="flex items-center gap-0.5 p-0.5 bg-[#0c1015] border border-[#202b38] rounded-md">
          <button
            onClick={toggleSound}
            data-sound="none"
            title={
              soundEnabled
                ? "Ses Efektleri: Açık (Kapatmak için tıkla)"
                : "Ses Efektleri: Kapalı (Açmak için tıkla)"
            }
            className={`p-1.5 rounded transition-all duration-150 active:scale-[0.94] cursor-pointer ${
              soundEnabled
                ? "text-[#4da8e8] bg-[#3898db]/15 hover:bg-[#3898db]/25"
                : "text-[#5f7489] hover:text-[#8ea3b8]"
            }`}
          >
            {soundEnabled ? (
              <Volume2 className="w-3.5 h-3.5" />
            ) : (
              <VolumeX className="w-3.5 h-3.5" />
            )}
          </button>

          <button
            onClick={toggleTypingSound}
            data-sound="none"
            disabled={!soundEnabled}
            title={
              !soundEnabled
                ? "Klavye yazma sesi için önce ses efektlerini açın"
                : typingSoundEnabled
                  ? "Klavye Yazma Sesi: Açık"
                  : "Klavye Yazma Sesi: Kapalı"
            }
            className={`p-1.5 rounded transition-all duration-150 active:scale-[0.94] cursor-pointer disabled:opacity-35 disabled:cursor-not-allowed ${
              soundEnabled && typingSoundEnabled
                ? "text-[#4da8e8] bg-[#3898db]/15 hover:bg-[#3898db]/25"
                : "text-[#5f7489] hover:text-[#8ea3b8]"
            }`}
          >
            <Keyboard className="w-3.5 h-3.5" />
          </button>
        </div>

        <button
          disabled={isEnriching}
          onClick={() => enrichAllMissing(true)}
          title="Tüm kilitli olmayan oyunların en yüksek kaliteli kapak, hero banner, logo, HLTB ve Metacritic verilerini otomatik güncelle"
          className="px-2.5 py-1.5 rounded-md text-xs font-medium bg-[#172029] hover:bg-[#1e2a36] text-[#c5d5e6] border border-[#232f3d] flex items-center gap-1.5 transition-all duration-150 active:scale-[0.98] disabled:opacity-50 cursor-pointer whitespace-nowrap"
        >
          <Sparkles
            className={`w-3.5 h-3.5 text-[#3898db] ${isEnriching ? "animate-spin" : ""}`}
          />
          <span className="hidden lg:inline">
            {isEnriching ? "Güncelleniyor..." : "En İyi Görselleri Çek"}
          </span>
        </button>

        <button
          disabled={isScanning}
          onClick={() => runScan(false)}
          title="Steam, Epic, GOG, Xbox, Riot, Ubisoft, EA ve Battle.net kurulu oyunlarını hızlı tara"
          className="px-2.5 py-1.5 rounded-md text-xs font-semibold bg-[#3898db]/15 hover:bg-[#3898db]/25 text-[#4da8e8] border border-[#3898db]/35 flex items-center gap-1.5 transition-all duration-150 active:scale-[0.98] disabled:opacity-50 cursor-pointer whitespace-nowrap"
        >
          <RefreshCw className={`w-3.5 h-3.5 ${isScanning ? "animate-spin" : ""}`} />
          <span>{isScanning ? "Taranıyor..." : "Hızlı Tara"}</span>
        </button>
      </div>
    </header>
  );
}
