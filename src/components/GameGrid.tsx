import {
  CloudDownload,
  Compass,
  FolderOpen,
  HardDrive,
  Info,
  Play,
  Radar,
  Settings,
  Square,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import {
  formatBytes,
  formatHltbHours,
  formatPlaytime,
  resolveImageSrc,
  sourceBadgeClass,
  sourceLabel,
} from "../lib/format";
import { api } from "../lib/tauri";
import { useLauncherStore } from "../stores/useLauncherStore";
import type { GameRecord } from "../types/game";
import { GameCard } from "./GameCard";

function FeaturedHeroBanner({ game }: { game: GameRecord }) {
  const {
    selectGame,
    launchGame,
    stopTracking,
    runningGame,
    showToast,
  } = useLauncherStore();

  const [heroStage, setHeroStage] = useState<0 | 1 | 2 | 3 | 4>(0);
  const [logoStage, setLogoStage] = useState<0 | 1 | 2>(0);
  const [previousHero, setPreviousHero] = useState<{ src: string; blurred: boolean } | null>(null);
  const [displayedHero, setDisplayedHero] = useState<{ src: string; blurred: boolean } | null>(null);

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
      if (src) return { src, blurred: false };
    }
    if (heroStage <= 1 && game.metadata.heroUrl) {
      return { src: game.metadata.heroUrl, blurred: false };
    }
    if (heroStage <= 2) {
      const src = resolveImageSrc(game.metadata.coverLocalPath, game.metadata.coverUrl);
      if (src) return { src, blurred: true };
    }
    if (heroStage <= 3 && game.metadata.coverUrl) {
      return { src: game.metadata.coverUrl, blurred: true };
    }
    return null;
  }, [
    heroStage,
    game.metadata.heroLocalPath,
    game.metadata.heroUrl,
    game.metadata.coverLocalPath,
    game.metadata.coverUrl,
  ]);

  useEffect(() => {
    if (candidateHero?.src !== displayedHero?.src) {
      if (displayedHero) {
        setPreviousHero(displayedHero);
      }
      setDisplayedHero(candidateHero);
    }
  }, [candidateHero, displayedHero]);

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
      await launchGame(game.id);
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
    <section className="relative w-full h-[276px] sm:h-[296px] overflow-hidden bg-[#131920] shrink-0">
      {/* Previous backdrop underneath for flicker-free crossfade */}
      {previousHero && (
        <img
          src={previousHero.src}
          alt=""
          aria-hidden="true"
          className={`absolute inset-0 w-full h-full object-cover object-center ${
            previousHero.blurred ? "blur-md scale-110 opacity-40" : "opacity-65"
          }`}
        />
      )}

      {/* Active crossfading splash art */}
      {displayedHero ? (
        <img
          key={displayedHero.src}
          src={displayedHero.src}
          alt={game.title}
          onError={() =>
            setHeroStage((s) => (s < 4 ? ((s + 1) as 0 | 1 | 2 | 3 | 4) : 4))
          }
          className={`absolute inset-0 w-full h-full object-cover object-center animate-backdrop-fade ${
            displayedHero.blurred ? "blur-md scale-110 opacity-45" : "opacity-75"
          }`}
        />
      ) : (
        <div className="absolute inset-0 bg-gradient-to-br from-[#1b2938] via-[#131c26] to-[#0f1419]" />
      )}

      {/* Calm Steam Deep Dusk Gradients fading seamlessly into #0f1419 */}
      <div className="absolute inset-0 bg-gradient-to-t from-[#0f1419] via-[#0f1419]/60 to-[#0f1419]/20" />
      <div className="absolute inset-0 bg-gradient-to-r from-[#0f1419]/85 via-[#0f1419]/35 to-transparent" />

      {/* Hero Foreground Content */}
      <div className="relative z-10 h-full px-6 pb-5 pt-6 flex flex-col justify-end">
        {/* Subtle platform & install badges */}
        <div className="flex items-center gap-2 mb-2">
          <span
            className={`px-2 py-0.5 text-[10.5px] font-semibold rounded border backdrop-blur-sm ${sourceBadgeClass(
              game.source
            )}`}
          >
            {sourceLabel(game.source)}
          </span>
          <span
            className={`px-2 py-0.5 text-[10.5px] font-medium rounded border backdrop-blur-sm ${
              game.isInstalled
                ? "bg-[#172029]/80 text-[#9de66a] border-[#2d4a26]"
                : "bg-[#172029]/80 text-[#8ea3b8] border-[#232f3d]"
            }`}
          >
            {game.isInstalled ? "Yüklü" : "Bulut Kütüphanesi"}
          </span>
        </div>

        {/* Game Logo or Crisp Title */}
        <div className="mb-4 min-h-[40px] flex items-end">
          {logoSrc ? (
            <img
              key={logoSrc}
              src={logoSrc}
              alt={game.title}
              onError={() =>
                setLogoStage((s) => (s < 2 ? ((s + 1) as 0 | 1 | 2) : 2))
              }
              className="max-h-14 max-w-sm object-contain drop-shadow-[0_4px_14px_rgba(0,0,0,0.85)]"
            />
          ) : (
            <h1 className="text-2xl sm:text-3xl font-bold text-[#e6edf5] tracking-tight drop-shadow-[0_2px_10px_rgba(0,0,0,0.65)] truncate">
              {game.title}
            </h1>
          )}
        </div>

        {/* Action Buttons + Calm Inline Stat Chips Row */}
        <div className="flex flex-wrap items-center justify-between gap-4">
          {/* Left: Primary Play + Detaylar + Folder */}
          <div className="flex items-center gap-2.5">
            {isRunning ? (
              <button
                data-sound="remove"
                onClick={() => stopTracking()}
                className="h-10 px-6 rounded-md bg-rose-600/90 hover:bg-rose-500 text-white font-bold text-sm tracking-wide flex items-center gap-2 transition-all active:scale-[0.98] cursor-pointer"
              >
                <Square className="w-3.5 h-3.5 fill-current" />
                DURDUR
              </button>
            ) : game.isInstalled ? (
              <button
                data-sound="launch"
                onClick={() => launchGame(game.id)}
                className="h-10 px-8 rounded-md steam-play-btn text-white font-bold text-sm tracking-wide flex items-center gap-2 active:scale-[0.98] cursor-pointer"
              >
                <Play className="w-4 h-4 fill-current" />
                OYNA
              </button>
            ) : (
              <button
                onClick={handleStoreAction}
                className="h-10 px-6 rounded-md steam-install-btn text-white font-semibold text-sm tracking-wide flex items-center gap-2 active:scale-[0.98] cursor-pointer"
              >
                <CloudDownload className="w-4 h-4" />
                YÜKLE / AÇ
              </button>
            )}

            <button
              onClick={() => selectGame(game.id)}
              title="Oyun detaylarını görüntüle"
              className="h-10 px-3.5 rounded-md bg-[#172029]/90 hover:bg-[#1f2b37] border border-[#232f3d] hover:border-[#324357] text-xs font-medium text-[#d4e0ec] hover:text-[#e6edf5] backdrop-blur-sm flex items-center gap-1.5 transition-all active:scale-[0.98] cursor-pointer"
            >
              <Info className="w-3.5 h-3.5 text-[#3898db]" />
              Detaylar
            </button>

            {game.installPath && (
              <button
                onClick={handleOpenFolder}
                title="Kurulum klasörünü aç"
                className="h-10 w-10 rounded-md bg-[#172029]/90 hover:bg-[#1f2b37] border border-[#232f3d] hover:border-[#324357] text-[#8ea3b8] hover:text-[#e6edf5] backdrop-blur-sm flex items-center justify-center transition-all active:scale-[0.96] cursor-pointer"
              >
                <FolderOpen className="w-4 h-4" />
              </button>
            )}
          </div>

          {/* Right: 4 Calm Inline Stat Chips matching Option C Mockup */}
          <div className="flex flex-wrap items-center gap-2">
            <div className="bg-[#172029]/90 border border-[#232f3d] rounded-md px-3.5 py-1.5 backdrop-blur-sm min-w-[88px]">
              <div className="text-[10.5px] text-[#5f7489] leading-tight">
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

            <div className="bg-[#172029]/90 border border-[#232f3d] rounded-md px-3.5 py-1.5 backdrop-blur-sm min-w-[78px]">
              <div className="text-[10.5px] text-[#5f7489] leading-tight">Süre</div>
              <div className="text-xs font-semibold text-[#e6edf5] mt-0.5 leading-tight">
                {game.playtimeSeconds > 0 ? formatPlaytime(game.playtimeSeconds) : "—"}
              </div>
            </div>

            <div className="bg-[#172029]/90 border border-[#232f3d] rounded-md px-3.5 py-1.5 backdrop-blur-sm min-w-[78px]">
              <div className="text-[10.5px] text-[#5f7489] leading-tight">Metacritic</div>
              <div className={`text-xs font-semibold mt-0.5 leading-tight ${metacriticColor}`}>
                {game.metadata.metacriticScore ?? "—"}
              </div>
            </div>

            <div className="bg-[#172029]/90 border border-[#232f3d] rounded-md px-3.5 py-1.5 backdrop-blur-sm min-w-[92px]">
              <div className="text-[10.5px] text-[#5f7489] leading-tight">HLTB %100</div>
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
    hoveredGameId,
    setHoveredGameId,
    searchQuery,
    installFilter,
    sourceFilter,
    sortBy,
    selectGame,
    deleteGame,
    setActiveTab,
    runScan,
    isScanning,
  } = useLauncherStore();

  // Gentle debounce on hover preview so fast mouse sweeps never cause jarring banner jumps
  const [debouncedHoverId, setDebouncedHoverId] = useState<string | null>(hoveredGameId);

  useEffect(() => {
    const timer = window.setTimeout(() => {
      setDebouncedHoverId(hoveredGameId);
    }, 90);
    return () => window.clearTimeout(timer);
  }, [hoveredGameId]);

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

  const featuredGame = useMemo(() => {
    if (debouncedHoverId) {
      const hovered = games.find((g) => g.id === debouncedHoverId);
      if (hovered) return hovered;
    }

    const pool = filteredAndSorted.length > 0 ? filteredAndSorted : games;
    if (pool.length === 0) return null;

    // Prefer last-played installed game, else first installed game with hero art, else first installed
    const installed = pool.filter((g) => g.isInstalled);
    const lastPlayed = [...installed]
      .filter((g) => g.lastPlayedAt)
      .sort((a, b) => (b.lastPlayedAt ?? "").localeCompare(a.lastPlayedAt ?? ""))[0];
    if (lastPlayed) return lastPlayed;

    return (
      installed.find((g) => g.metadata.heroLocalPath || g.metadata.heroUrl) ??
      installed[0] ??
      pool[0]
    );
  }, [debouncedHoverId, filteredAndSorted, games]);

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
      {/* Top Featured / Hovered Splash Art Hero Stage */}
      {featuredGame && <FeaturedHeroBanner game={featuredGame} />}

      {/* Calm, Uncluttered Library Cover Grid */}
      <div className="px-6 pt-3 pb-10">
        <div className="flex items-center justify-between gap-4 mb-3.5">
          <h2 className="text-[11px] font-semibold tracking-[0.12em] uppercase text-[#8ea3b8]">
            KÜTÜPHANE
          </h2>
          <div className="flex items-center gap-3 text-[11px] text-[#5f7489]">
            <span>{filteredAndSorted.length} oyun</span>
            <span className="inline-flex items-center gap-1">
              <HardDrive className="w-3 h-3 text-[#3898db]" />
              {formatBytes(totalDiskBytes)}
            </span>
          </div>
        </div>

        {filteredAndSorted.length === 0 ? (
          <div className="bg-[#172029] border border-[#232f3d] rounded-lg p-10 text-center text-xs text-[#8ea3b8]">
            Arama veya filtre kriterlerine uyan oyun bulunamadı.
          </div>
        ) : (
          <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 2xl:grid-cols-7 gap-4">
            {filteredAndSorted.map((game, index) => (
              <GameCard
                key={game.id}
                game={game}
                index={index}
                isFeatured={featuredGame?.id === game.id}
                onSelect={selectGame}
                onHover={setHoveredGameId}
                onDelete={deleteGame}
              />
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
