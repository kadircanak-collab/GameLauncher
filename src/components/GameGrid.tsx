import {
  Clock,
  Cloud,
  CloudDownload,
  Compass,
  FolderOpen,
  HardDrive,
  Heart,
  Info,
  Play,
  Radar,
  Settings,
  Square,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import {
  formatBytes,
  formatHltbHours,
  formatPlaytime,
  formatRelativeDate,
  resolveImageSrc,
  sourceBadgeClass,
  sourceLabel,
} from "../lib/format";
import { api } from "../lib/tauri";
import { useLauncherStore } from "../stores/useLauncherStore";
import type { GameRecord } from "../types/game";
import { GameCard } from "./GameCard";

const GRID_BATCH_SIZE = 30;

function FeaturedHeroBanner({ game }: { game: GameRecord }) {
  const {
    selectGame,
    launchGame,
    openStorePage,
    toggleFavorite,
    stopTracking,
    runningGame,
    showToast,
  } = useLauncherStore();

  const [heroStage, setHeroStage] = useState<0 | 1 | 2 | 3 | 4>(0);
  const [logoStage, setLogoStage] = useState<0 | 1 | 2>(0);
  const [previousHero, setPreviousHero] = useState<{ src: string; isCoverFallback: boolean } | null>(
    null
  );
  const [displayedHero, setDisplayedHero] = useState<{ src: string; isCoverFallback: boolean } | null>(
    null
  );

  const isRunning = runningGame?.gameId === game.id;

  useEffect(() => {
    setHeroStage(0);
    setLogoStage(0);
  }, [
    game.id,
    game.metadata.heroLocalPath,
    game.metadata.heroUrl,
    game.metadata.coverLocalPath,
    game.metadata.coverUrl,
    game.metadata.logoLocalPath,
    game.metadata.logoUrl,
  ]);

  const candidateHero = useMemo(() => {
    if (heroStage === 0) {
      const src = resolveImageSrc(game.metadata.heroLocalPath, game.metadata.heroUrl);
      if (src) return { src, isCoverFallback: false };
    }
    if (heroStage <= 1 && game.metadata.heroUrl) {
      return { src: game.metadata.heroUrl, isCoverFallback: false };
    }
    if (heroStage <= 2) {
      const src = resolveImageSrc(game.metadata.coverLocalPath, game.metadata.coverUrl);
      if (src) return { src, isCoverFallback: true };
    }
    if (heroStage <= 3 && game.metadata.coverUrl) {
      return { src: game.metadata.coverUrl, isCoverFallback: true };
    }
    return null;
  }, [
    heroStage,
    game.metadata.heroLocalPath,
    game.metadata.heroUrl,
    game.metadata.coverLocalPath,
    game.metadata.coverUrl,
  ]);

  // Crossfade hero cleanly AND release previousHero from DOM after 400ms to free GPU bitmap memory!
  useEffect(() => {
    if (candidateHero?.src !== displayedHero?.src) {
      if (displayedHero) {
        setPreviousHero(displayedHero);
      }
      setDisplayedHero(candidateHero);
    }
  }, [candidateHero, displayedHero]);

  useEffect(() => {
    if (!previousHero) return;
    const timer = window.setTimeout(() => setPreviousHero(null), 400);
    return () => window.clearTimeout(timer);
  }, [previousHero]);

  const logoSrc = useMemo(() => {
    if (logoStage === 0) {
      return resolveImageSrc(game.metadata.logoLocalPath, game.metadata.logoUrl);
    }
    if (logoStage === 1) {
      return game.metadata.logoUrl;
    }
    return null;
  }, [logoStage, game.metadata.logoLocalPath, game.metadata.logoUrl]);

  async function handleOpenFolder() {
    try {
      await api.openGameFolder(game.id);
    } catch (err) {
      showToast("error", String(err));
    }
  }

  async function handleStoreAction() {
    if (game.launchUri) {
      await openStorePage(game.id);
    } else {
      selectGame(game.id);
    }
  }

  const metacriticColor =
    game.metadata.metacriticScore == null
      ? "text-[#8ea3b8]"
      : game.metadata.metacriticScore >= 75
        ? "text-[#84e652]"
        : game.metadata.metacriticScore >= 50
          ? "text-[#ffd85e]"
          : "text-[#ff7070]";

  return (
    <section className="relative w-full h-[248px] sm:h-[264px] overflow-hidden bg-[#131920] shrink-0">
      {/* Temporary crossfade layer (automatically unmounted after 400ms) */}
      {previousHero && (
        <img
          src={previousHero.src}
          alt=""
          aria-hidden="true"
          decoding="async"
          className={`absolute inset-0 w-full h-full object-cover object-center ${
            previousHero.isCoverFallback ? "opacity-30" : "opacity-60"
          }`}
        />
      )}

      {/* Active Splash Art (no heavy CSS blur-md GPU filter) */}
      {displayedHero ? (
        <img
          key={displayedHero.src}
          src={displayedHero.src}
          alt={game.title}
          decoding="async"
          onError={() =>
            setHeroStage((s) => (s < 4 ? ((s + 1) as 0 | 1 | 2 | 3 | 4) : 4))
          }
          className={`absolute inset-0 w-full h-full object-cover object-center animate-backdrop-fade ${
            displayedHero.isCoverFallback ? "opacity-35" : "opacity-75"
          }`}
        />
      ) : (
        <div className="absolute inset-0 bg-gradient-to-br from-[#1b2938] via-[#131c26] to-[#0f1419]" />
      )}

      {/* Steam Deep Dusk Gradients fading seamlessly into #0f1419 */}
      <div className="absolute inset-0 bg-gradient-to-t from-[#0f1419] via-[#0f1419]/60 to-[#0f1419]/20" />
      <div className="absolute inset-0 bg-gradient-to-r from-[#0f1419]/88 via-[#0f1419]/35 to-transparent" />

      {/* Hero Foreground Content */}
      <div className="relative z-10 h-full px-6 pb-5 pt-5 flex flex-col justify-end">
        <div className="flex items-center gap-2 mb-2">
          <span
            className={`px-2 py-0.5 text-[10.5px] font-semibold rounded border bg-[#0f151d]/90 ${sourceBadgeClass(
              game.source
            )}`}
          >
            {sourceLabel(game.source)}
          </span>
          <span
            className={`px-2 py-0.5 text-[10.5px] font-medium rounded border ${
              game.isInstalled
                ? "bg-[#142218]/90 text-[#9de66a] border-[#2d4a26]"
                : "bg-[#172029]/90 text-[#8ea3b8] border-[#232f3d]"
            }`}
          >
            {game.isInstalled ? "Yüklü" : "Bulut Kütüphanesi"}
          </span>
        </div>

        {/* Game Logo or Crisp Title */}
        <div className="mb-3.5 min-h-[38px] flex items-end">
          {logoSrc ? (
            <img
              key={logoSrc}
              src={logoSrc}
              alt={game.title}
              decoding="async"
              onError={() =>
                setLogoStage((s) => (s < 2 ? ((s + 1) as 0 | 1 | 2) : 2))
              }
              className="max-h-14 max-w-sm object-contain drop-shadow-[0_4px_12px_rgba(0,0,0,0.85)]"
            />
          ) : (
            <h1 className="text-2xl sm:text-3xl font-bold text-[#e6edf5] tracking-tight drop-shadow-[0_2px_10px_rgba(0,0,0,0.65)] truncate">
              {game.title}
            </h1>
          )}
        </div>

        {/* Action Buttons + Steam Inline Stat Strip */}
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div className="flex items-center gap-2.5">
            {isRunning ? (
              <button
                data-sound="remove"
                onClick={() => stopTracking()}
                className="h-9 px-6 rounded-[5px] bg-rose-600/90 hover:bg-rose-500 text-white font-bold text-xs tracking-wide flex items-center gap-2 transition-colors active:scale-[0.98] cursor-pointer"
              >
                <Square className="w-3.5 h-3.5 fill-current" />
                DURDUR
              </button>
            ) : game.isInstalled ? (
              <button
                data-sound="launch"
                onClick={() => launchGame(game.id)}
                className="h-9 px-7 rounded-[5px] steam-play-btn text-white font-bold text-xs tracking-wide flex items-center gap-2 active:scale-[0.98] cursor-pointer"
              >
                <Play className="w-3.5 h-3.5 fill-current" />
                OYNA
              </button>
            ) : (
              <button
                onClick={handleStoreAction}
                className="h-9 px-5 rounded-[5px] steam-install-btn text-white font-semibold text-xs tracking-wide flex items-center gap-2 active:scale-[0.98] cursor-pointer"
              >
                <CloudDownload className="w-3.5 h-3.5" />
                YÜKLE / AÇ
              </button>
            )}

            <button
              onClick={() => selectGame(game.id)}
              title="Oyun detaylarını görüntüle (veya karta çift tıkla)"
              className="h-9 px-3.5 rounded-[5px] bg-[#172029]/95 hover:bg-[#1f2b37] border border-[#263445] text-xs font-medium text-[#d4e0ec] hover:text-[#e6edf5] flex items-center gap-1.5 transition-colors cursor-pointer"
            >
              <Info className="w-3.5 h-3.5 text-[#3898db]" />
              Detaylar
            </button>

            <button
              onClick={() => toggleFavorite(game.id)}
              title={game.favorite ? "Favorilerden çıkar" : "Favorilere ekle"}
              className={`h-9 w-9 rounded-[5px] border flex items-center justify-center transition-colors cursor-pointer ${
                game.favorite
                  ? "bg-rose-500/20 border-rose-400/50 text-rose-400"
                  : "bg-[#172029]/95 hover:bg-[#1f2b37] border-[#263445] text-[#8ea3b8] hover:text-rose-400"
              }`}
            >
              <Heart className={`w-4 h-4 ${game.favorite ? "fill-current" : ""}`} />
            </button>

            {game.installPath && (
              <button
                onClick={handleOpenFolder}
                title="Kurulum klasörünü aç"
                className="h-9 w-9 rounded-[5px] bg-[#172029]/95 hover:bg-[#1f2b37] border border-[#263445] text-[#8ea3b8] hover:text-[#e6edf5] flex items-center justify-center transition-colors cursor-pointer"
              >
                <FolderOpen className="w-4 h-4" />
              </button>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <div className="bg-[#151e27]/95 border border-[#233140] rounded-[5px] px-3 py-1.5 min-w-[84px]">
              <div className="text-[10px] text-[#687e94] leading-tight">
                {game.isInstalled ? "Boyut" : "Gereken Alan"}
              </div>
              <div className="text-xs font-semibold text-[#e6edf5] mt-0.5 leading-tight">
                {game.isInstalled
                  ? formatBytes(game.diskSizeBytes)
                  : game.metadata.estimatedSizeBytes
                    ? `~${formatBytes(game.metadata.estimatedSizeBytes)}`
                    : "Bulut"}
              </div>
            </div>

            <div className="bg-[#151e27]/95 border border-[#233140] rounded-[5px] px-3 py-1.5 min-w-[74px]">
              <div className="text-[10px] text-[#687e94] leading-tight">Süre</div>
              <div className="text-xs font-semibold text-[#e6edf5] mt-0.5 leading-tight">
                {game.playtimeSeconds > 0 ? formatPlaytime(game.playtimeSeconds) : "—"}
              </div>
            </div>

            <div className="bg-[#151e27]/95 border border-[#233140] rounded-[5px] px-3 py-1.5 min-w-[74px]">
              <div className="text-[10px] text-[#687e94] leading-tight">Metacritic</div>
              <div className={`text-xs font-semibold mt-0.5 leading-tight ${metacriticColor}`}>
                {game.metadata.metacriticScore ?? "—"}
              </div>
            </div>

            <div className="bg-[#151e27]/95 border border-[#233140] rounded-[5px] px-3 py-1.5 min-w-[86px]">
              <div className="text-[10px] text-[#687e94] leading-tight">HLTB %100</div>
              <div className="text-xs font-semibold text-[#e6edf5] mt-0.5 leading-tight">
                {formatHltbHours(game.metadata.hltbCompletionistHours)}
              </div>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}

export function GameGrid() {
  const {
    games,
    hoveredGameId: previewedGameId,
    setHoveredGameId: setPreviewedGameId,
    searchQuery,
    installFilter,
    sourceFilter,
    sortBy,
    selectGame,
    toggleFavorite,
    deleteGame,
    launchGame,
    setActiveTab,
    runScan,
    isScanning,
  } = useLauncherStore();

  const [visibleCloudCount, setVisibleCloudCount] = useState<number>(GRID_BATCH_SIZE);
  const loadMoreSentinelRef = useRef<HTMLDivElement | null>(null);

  // Reset progressive batch window whenever filters/sorting change
  useEffect(() => {
    setVisibleCloudCount(GRID_BATCH_SIZE);
  }, [searchQuery, installFilter, sourceFilter, sortBy]);

  const filteredAndSorted = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    const list = games.filter((g) => {
      if (installFilter === "installed" && !g.isInstalled) return false;
      if (installFilter === "uninstalled" && g.isInstalled) return false;
      if (installFilter === "favorites" && !g.favorite) return false;
      if (sourceFilter !== "all" && g.source !== sourceFilter) return false;
      if (q && !g.title.toLowerCase().includes(q)) return false;
      return true;
    });

    return [...list].sort((a, b) => {
      switch (sortBy) {
        case "playtime":
          return b.playtimeSeconds - a.playtimeSeconds;
        case "metacritic":
          return (b.metadata.metacriticScore ?? -1) - (a.metadata.metacriticScore ?? -1);
        case "size":
          return (
            (b.diskSizeBytes ?? b.metadata.estimatedSizeBytes ?? -1) -
            (a.diskSizeBytes ?? a.metadata.estimatedSizeBytes ?? -1)
          );
        case "lastPlayed":
          return (b.lastPlayedAt ?? "").localeCompare(a.lastPlayedAt ?? "");
        default:
          return a.title.localeCompare(b.title, "tr");
      }
    });
  }, [games, searchQuery, installFilter, sourceFilter, sortBy]);

  // Steam Library Home shelves when browsing normally (no active search & "all" filter)
  const isSteamShelfMode =
    !searchQuery.trim() && installFilter === "all" && sourceFilter === "all";

  const recentGames = useMemo(() => {
    if (!isSteamShelfMode) return [];
    return [...games]
      .filter((g) => g.isInstalled && g.lastPlayedAt && g.playtimeSeconds >= 60)
      .sort((a, b) => (b.lastPlayedAt ?? "").localeCompare(a.lastPlayedAt ?? ""))
      .slice(0, 6);
  }, [games, isSteamShelfMode]);

  const favoriteShelf = useMemo(
    () => (isSteamShelfMode ? filteredAndSorted.filter((g) => g.favorite) : []),
    [filteredAndSorted, isSteamShelfMode]
  );

  const installedShelf = useMemo(
    () => (isSteamShelfMode ? filteredAndSorted.filter((g) => g.isInstalled) : []),
    [filteredAndSorted, isSteamShelfMode]
  );

  const cloudOrFilteredList = useMemo(
    () =>
      isSteamShelfMode
        ? filteredAndSorted.filter((g) => !g.isInstalled)
        : filteredAndSorted,
    [filteredAndSorted, isSteamShelfMode]
  );

  const visibleMainCards = useMemo(
    () => cloudOrFilteredList.slice(0, visibleCloudCount),
    [cloudOrFilteredList, visibleCloudCount]
  );

  const hasMoreCards = visibleMainCards.length < cloudOrFilteredList.length;

  // Automatically load next 30 cards when scrolling near bottom (zero initial RAM spike!)
  useEffect(() => {
    const sentinel = loadMoreSentinelRef.current;
    if (!sentinel || !hasMoreCards) return;

    const observer = new IntersectionObserver(
      (entries) => {
        if (entries[0]?.isIntersecting) {
          setVisibleCloudCount((prev) => prev + GRID_BATCH_SIZE);
        }
      },
      { rootMargin: "320px" }
    );
    observer.observe(sentinel);
    return () => observer.disconnect();
  }, [hasMoreCards, visibleMainCards.length]);

  const featuredGame = useMemo(() => {
    if (previewedGameId) {
      const selected = games.find((g) => g.id === previewedGameId);
      if (selected) return selected;
    }

    const pool = filteredAndSorted.length > 0 ? filteredAndSorted : games;
    if (pool.length === 0) return null;

    const installed = pool.filter((g) => g.isInstalled);
    const lastPlayed = [...installed]
      .filter((g) => g.lastPlayedAt && g.playtimeSeconds >= 60)
      .sort((a, b) => (b.lastPlayedAt ?? "").localeCompare(a.lastPlayedAt ?? ""))[0];
    if (lastPlayed) return lastPlayed;

    return (
      installed.find((g) => g.metadata.heroLocalPath || g.metadata.heroUrl) ??
      installed[0] ??
      pool[0]
    );
  }, [previewedGameId, filteredAndSorted, games]);

  const totalDiskBytes = useMemo(
    () =>
      filteredAndSorted.reduce(
        (acc, g) => acc + (g.isInstalled && g.diskSizeBytes ? g.diskSizeBytes : 0),
        0
      ),
    [filteredAndSorted]
  );

  if (games.length === 0) {
    return (
      <div className="h-full flex items-center justify-center p-8 animate-view-in">
        <div className="max-w-lg w-full bg-[#172029] border border-[#232f3d] rounded-xl p-8 text-center space-y-5 shadow-2xl">
          <div className="w-14 h-14 mx-auto rounded-xl bg-[#0c1015] border border-[#202b38] flex items-center justify-center">
            <Compass className="w-7 h-7 text-[#3898db]" />
          </div>
          <div>
            <h2 className="text-lg font-bold text-[#e6edf5]">Kütüphanen Henüz Boş</h2>
            <p className="text-xs text-[#8ea3b8] mt-2 leading-relaxed">
              Bilgisayarındaki Steam, Epic Games, GOG, Xbox, Riot ve 3. parti oyunlarını otomatik
              tarayabilir veya yüklü olmayan oyunların için hesaplarını bağlayabilirsin.
            </p>
          </div>
          <div className="flex flex-wrap items-center justify-center gap-3 pt-1">
            <button
              disabled={isScanning}
              onClick={() => runScan(true)}
              className="px-5 py-2.5 rounded-md text-xs font-semibold steam-install-btn text-white flex items-center gap-2 active:scale-[0.98] cursor-pointer disabled:opacity-50"
            >
              <Radar className={`w-4 h-4 ${isScanning ? "animate-spin" : ""}`} />
              {isScanning ? "Tüm Diskler Taranıyor..." : "Tüm Bilgisayarı Tara"}
            </button>
            <button
              onClick={() => setActiveTab("settings")}
              className="px-5 py-2.5 rounded-md text-xs font-medium bg-[#131920] hover:bg-[#1c2632] text-[#d4e0ec] border border-[#232f3d] flex items-center gap-2 active:scale-[0.98] cursor-pointer"
            >
              <Settings className="w-4 h-4 text-[#8ea3b8]" />
              Steam / Epic / GOG Bağla
            </button>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="h-full overflow-y-auto bg-[#0f1419] animate-view-in">
      {/* Top Steam Showcase Banner */}
      {featuredGame && <FeaturedHeroBanner game={featuredGame} />}

      {/* Steam Library Home Shelves */}
      <div className="px-6 pt-3 pb-12 space-y-8">
        {/* Shelf 0: FAVORİLER (Dedicated Favorites Shelf) */}
        {isSteamShelfMode && favoriteShelf.length > 0 && (
          <section>
            <div className="flex items-center justify-between gap-4 mb-3 border-b border-[#1c2632] pb-2">
              <h2 className="text-[11px] font-semibold tracking-[0.12em] uppercase text-[#e6b4c0] flex items-center gap-2">
                <Heart className="w-3.5 h-3.5 text-rose-400 fill-rose-400" />
                FAVORİLER ({favoriteShelf.length})
              </h2>
              <span className="text-[11px] text-[#5f7489]">
                Önizle: 1 tık • Detay: çift tık
              </span>
            </div>

            <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 2xl:grid-cols-7 gap-4">
              {favoriteShelf.map((game, index) => (
                <GameCard
                  key={`fav-shelf-${game.id}`}
                  game={game}
                  index={index}
                  isFeatured={featuredGame?.id === game.id}
                  onPreview={setPreviewedGameId}
                  onOpenDetail={selectGame}
                  onToggleFavorite={toggleFavorite}
                  onDelete={deleteGame}
                  onPlay={launchGame}
                />
              ))}
            </div>
          </section>
        )}

        {/* Shelf 1: SON OYNANANLAR (Steam "Recent Games" Shelf) */}
        {isSteamShelfMode && recentGames.length > 0 && (
          <section>
            <div className="flex items-center justify-between gap-4 mb-3 border-b border-[#1c2632] pb-2">
              <h2 className="text-[11px] font-semibold tracking-[0.12em] uppercase text-[#9db4ca] flex items-center gap-2">
                <Clock className="w-3.5 h-3.5 text-[#3898db]" />
                SON OYNANANLAR
              </h2>
              <span className="text-[11px] text-[#5f7489]">
                Hızlı devam et
              </span>
            </div>

            <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 gap-3.5">
              {recentGames.map((game, index) => (
                <div key={`recent-${game.id}`} className="space-y-1">
                  <GameCard
                    game={game}
                    index={index}
                    isFeatured={featuredGame?.id === game.id}
                    onPreview={setPreviewedGameId}
                    onOpenDetail={selectGame}
                    onToggleFavorite={toggleFavorite}
                    onDelete={deleteGame}
                    onPlay={launchGame}
                  />
                  <div className="px-0.5 text-[10.5px] text-[#6d849b] truncate">
                    Son: {formatRelativeDate(game.lastPlayedAt)}
                  </div>
                </div>
              ))}
            </div>
          </section>
        )}

        {/* Shelf 2: YÜKLÜ OYUNLAR (Steam "Ready to Play" Shelf) */}
        {isSteamShelfMode && installedShelf.length > 0 && (
          <section>
            <div className="flex items-center justify-between gap-4 mb-3 border-b border-[#1c2632] pb-2">
              <h2 className="text-[11px] font-semibold tracking-[0.12em] uppercase text-[#9db4ca] flex items-center gap-2">
                <HardDrive className="w-3.5 h-3.5 text-[#6db634]" />
                YÜKLÜ OYUNLAR ({installedShelf.length})
              </h2>
              <span className="inline-flex items-center gap-1 text-[11px] text-[#7a92aa]">
                Toplam disk: <strong className="text-[#c7d6e6]">{formatBytes(totalDiskBytes)}</strong>
              </span>
            </div>

            <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 2xl:grid-cols-7 gap-4">
              {installedShelf.map((game, index) => (
                <GameCard
                  key={game.id}
                  game={game}
                  index={index}
                  isFeatured={featuredGame?.id === game.id}
                  onPreview={setPreviewedGameId}
                  onOpenDetail={selectGame}
                  onToggleFavorite={toggleFavorite}
                  onDelete={deleteGame}
                  onPlay={launchGame}
                />
              ))}
            </div>
          </section>
        )}

        {/* Shelf 3: BULUT KÜTÜPHANESİ / FİLTRELENMİŞ SONUÇLAR */}
        <section>
          <div className="flex items-center justify-between gap-4 mb-3 border-b border-[#1c2632] pb-2">
            <h2 className="text-[11px] font-semibold tracking-[0.12em] uppercase text-[#8ea3b8] flex items-center gap-2">
              {installFilter === "favorites" ? (
                <>
                  <Heart className="w-3.5 h-3.5 text-rose-400 fill-rose-400" />
                  FAVORİLER ({filteredAndSorted.length})
                </>
              ) : (
                <>
                  <Cloud className="w-3.5 h-3.5 text-[#3898db]" />
                  {isSteamShelfMode
                    ? `BULUT KÜTÜPHANESİ (${cloudOrFilteredList.length})`
                    : `KÜTÜPHANE (${filteredAndSorted.length})`}
                </>
              )}
            </h2>
            {!isSteamShelfMode && (
              <div className="flex items-center gap-3 text-[11px] text-[#5f7489]">
                <span>{filteredAndSorted.length} oyun</span>
                <span className="inline-flex items-center gap-1">
                  <HardDrive className="w-3 h-3 text-[#3898db]" />
                  {formatBytes(totalDiskBytes)}
                </span>
              </div>
            )}
          </div>

          {cloudOrFilteredList.length === 0 ? (
            installFilter === "favorites" ? (
              <div className="bg-[#172029] border border-[#232f3d] rounded-lg p-10 text-center space-y-2">
                <Heart className="w-6 h-6 text-rose-400/70 mx-auto" />
                <div className="text-sm font-semibold text-[#e6edf5]">Henüz favori oyunun yok</div>
                <p className="text-xs text-[#8ea3b8] max-w-md mx-auto">
                  Herhangi bir oyun kartının sağ üstündeki kalp simgesine veya üst özet çubuğundaki
                  kalp butonuna tıklayarak oyunları favorilerine ekleyebilirsin.
                </p>
              </div>
            ) : !isSteamShelfMode ? (
              <div className="bg-[#172029] border border-[#232f3d] rounded-lg p-10 text-center text-xs text-[#8ea3b8]">
                Arama veya filtre kriterlerine uyan oyun bulunamadı.
              </div>
            ) : (
              <div className="bg-[#131a22] border border-[#1e2936] rounded-lg p-6 text-center text-xs text-[#687e94]">
                Yüklü olmayan bulut oyunu bulunmuyor. Ayarlar&apos;dan Steam, Epic veya GOG hesabını
                bağlayabilirsin.
              </div>
            )
          ) : (
            <>
              <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 2xl:grid-cols-7 gap-4">
                {visibleMainCards.map((game, index) => (
                  <GameCard
                    key={game.id}
                    game={game}
                    index={index}
                    isFeatured={featuredGame?.id === game.id}
                    onPreview={setPreviewedGameId}
                    onOpenDetail={selectGame}
                    onToggleFavorite={toggleFavorite}
                    onDelete={deleteGame}
                    onPlay={launchGame}
                  />
                ))}
              </div>

              {hasMoreCards && (
                <div ref={loadMoreSentinelRef} className="pt-6 flex justify-center">
                  <button
                    type="button"
                    onClick={() => setVisibleCloudCount((prev) => prev + GRID_BATCH_SIZE)}
                    className="px-5 py-2 rounded-md bg-[#172029] hover:bg-[#1f2b37] border border-[#263445] text-xs font-medium text-[#b8cadc] hover:text-[#ffffff] transition-colors cursor-pointer"
                  >
                    Daha Fazla Göster ({cloudOrFilteredList.length - visibleMainCards.length} oyun
                    kaldı)
                  </button>
                </div>
              )}
            </>
          )}
        </section>
      </div>
    </div>
  );
}
