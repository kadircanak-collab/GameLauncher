import {
  ChevronDown,
  Heart,
  Home,
  PlayCircle,
  Search,
  Square,
  Trash2,
  X,
} from "lucide-react";
import { memo, useEffect, useMemo, useState } from "react";
import { resolveImageSrc } from "../lib/format";
import { soundEngine } from "../lib/sound";
import { useLauncherStore } from "../stores/useLauncherStore";
import type { GameRecord, SourceFilter } from "../types/game";

const SOURCE_TABS: { key: SourceFilter; label: string }[] = [
  { key: "all", label: "Hepsi" },
  { key: "steam", label: "Steam" },
  { key: "epic", label: "Epic" },
  { key: "gog", label: "GOG" },
  { key: "xbox", label: "Xbox" },
  { key: "riot", label: "Riot" },
  { key: "ubisoft", label: "Ubisoft" },
  { key: "ea", label: "EA" },
  { key: "battlenet", label: "Battle.net" },
  { key: "itch", label: "itch.io" },
  { key: "custom", label: "Harici" },
];

const INITIAL_UNINSTALLED_ROWS = 50;

const SidebarCoverThumb = memo(function SidebarCoverThumb({
  game,
  isRunning,
}: {
  game: GameRecord;
  isRunning: boolean;
}) {
  const [failedLocal, setFailedLocal] = useState(false);
  const [failedRemote, setFailedRemote] = useState(false);

  useEffect(() => {
    setFailedLocal(false);
    setFailedRemote(false);
  }, [game.metadata.coverLocalPath, game.metadata.coverUrl]);

  const localSrc = !failedLocal
    ? resolveImageSrc(game.metadata.coverLocalPath, null)
    : null;
  const remoteSrc = !failedRemote ? game.metadata.coverUrl : null;
  const coverSrc = localSrc ?? remoteSrc;

  function handleImgError() {
    if (localSrc && coverSrc === localSrc) {
      setFailedLocal(true);
    } else {
      setFailedRemote(true);
    }
  }

  const monogram =
    game.title
      .replace(/[^a-zA-Z0-9ğüşöçıİĞÜŞÖÇ ]/g, "")
      .trim()
      .split(/\s+/)
      .slice(0, 2)
      .map((w) => w[0])
      .join("")
      .toUpperCase()
      .slice(0, 2) || game.title.slice(0, 2).toUpperCase();

  return (
    <div className="relative shrink-0">
      <div
        className={`w-[18px] h-[22px] rounded-[2px] overflow-hidden border border-[#232f3d] bg-[#172029] ${
          !game.isInstalled ? "opacity-60 group-hover:opacity-95" : ""
        }`}
      >
        {coverSrc ? (
          <img
            src={coverSrc}
            alt=""
            width={18}
            height={22}
            loading="lazy"
            decoding="async"
            onError={handleImgError}
            className={`w-full h-full object-cover ${
              !game.isInstalled ? "grayscale-[50%] group-hover:grayscale-0" : ""
            }`}
          />
        ) : (
          <div className="w-full h-full flex items-center justify-center bg-[#182330] text-[7.5px] font-bold tracking-tighter text-[#7a92aa]">
            {monogram}
          </div>
        )}
      </div>

      {isRunning && (
        <span
          title="Şu an oynanıyor"
          className="absolute -bottom-0.5 -right-0.5 w-2 h-2 rounded-full bg-[#6db634] border border-[#131920]"
        />
      )}
    </div>
  );
});

const SidebarGameRow = memo(function SidebarGameRow({
  game,
  isSelected,
  isRunning,
  onPreview,
  onOpenDetail,
  onToggleFavorite,
  onDelete,
}: {
  game: GameRecord;
  isSelected: boolean;
  isRunning: boolean;
  onPreview: (id: string) => void;
  onOpenDetail: (id: string) => void;
  onToggleFavorite: (id: string) => void;
  onDelete: (id: string) => void;
}) {
  return (
    <div
      role="button"
      tabIndex={0}
      title="Önizlemek için tek tıkla • Detaylara girmek için çift tıkla"
      onClick={() => onPreview(game.id)}
      onDoubleClick={() => onOpenDetail(game.id)}
      onKeyDown={(e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          onOpenDetail(game.id);
        } else if (e.key === " ") {
          e.preventDefault();
          onPreview(game.id);
        }
      }}
      onMouseEnter={() => {
        soundEngine.playHover();
      }}
      className={`sidebar-row-perf relative h-[30px] px-2 flex items-center gap-2 text-left rounded-[4px] transition-colors duration-100 cursor-pointer group ${
        isSelected
          ? "bg-[#223447] text-[#e6edf5]"
          : "text-[#b8cadc] hover:bg-[#1a2531] hover:text-[#e6edf5]"
      }`}
    >
      {isSelected && (
        <span className="absolute left-0 top-1 bottom-1 w-[2.5px] rounded-r bg-[#3898db]" />
      )}

      <SidebarCoverThumb game={game} isRunning={isRunning} />

      <span
        className={`flex-1 min-w-0 truncate text-[12px] leading-none ${
          isRunning
            ? "text-[#8be04e] font-semibold"
            : game.isInstalled
              ? isSelected
                ? "text-[#ffffff] font-medium"
                : "text-[#dce6f0]"
              : "text-[#6c8299] group-hover:text-[#a6bdd4]"
        }`}
      >
        {game.title}
      </span>

      <button
        type="button"
        title={game.favorite ? "Favorilerden çıkar" : "Favorilere ekle"}
        onClick={(e) => {
          e.stopPropagation();
          onToggleFavorite(game.id);
        }}
        onDoubleClick={(e) => e.stopPropagation()}
        className={`p-0.5 rounded transition-opacity duration-100 shrink-0 cursor-pointer ${
          game.favorite
            ? "text-rose-400 opacity-100"
            : "opacity-0 group-hover:opacity-100 text-[#5f7489] hover:text-rose-400"
        }`}
      >
        <Heart className={`w-2.5 h-2.5 ${game.favorite ? "fill-current" : ""}`} />
      </button>

      <button
        type="button"
        data-sound="remove"
        title={`"${game.title}" oyununu listeden kaldır`}
        onClick={(e) => {
          e.stopPropagation();
          onDelete(game.id);
        }}
        onDoubleClick={(e) => e.stopPropagation()}
        className="opacity-0 group-hover:opacity-100 focus:opacity-100 p-1 rounded text-[#5f7489] hover:text-rose-400 hover:bg-rose-500/15 transition-opacity duration-100 shrink-0 cursor-pointer"
      >
        <Trash2 className="w-3 h-3" />
      </button>
    </div>
  );
});

export function Sidebar() {
  const {
    games,
    activeTab,
    setActiveTab,
    selectedGameId,
    selectGame,
    hoveredGameId: previewedGameId,
    setHoveredGameId: setPreviewedGameId,
    toggleFavorite,
    deleteGame,
    searchQuery,
    setSearchQuery,
    installFilter,
    setInstallFilter,
    sourceFilter,
    setSourceFilter,
    runningGame,
    stopTracking,
  } = useLauncherStore();

  function handlePreviewFromSidebar(id: string) {
    setActiveTab("library");
    selectGame(null);
    setPreviewedGameId(id);
  }

  const [favoritesOpen, setFavoritesOpen] = useState(true);
  const [installedOpen, setInstalledOpen] = useState(true);
  const [uninstalledOpen, setUninstalledOpen] = useState(false);
  const [uninstalledLimit, setUninstalledLimit] = useState(INITIAL_UNINSTALLED_ROWS);

  useEffect(() => {
    setUninstalledLimit(INITIAL_UNINSTALLED_ROWS);
  }, [searchQuery, sourceFilter, installFilter]);

  const filtered = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return games
      .filter((g) => {
        if (installFilter === "favorites" && !g.favorite) return false;
        if (installFilter === "installed" && !g.isInstalled) return false;
        if (installFilter === "uninstalled" && g.isInstalled) return false;
        if (sourceFilter !== "all" && g.source !== sourceFilter) return false;
        if (q && !g.title.toLowerCase().includes(q)) return false;
        return true;
      })
      .sort((a, b) => a.title.localeCompare(b.title, "tr"));
  }, [games, searchQuery, installFilter, sourceFilter]);

  const favoriteGames = useMemo(
    () => (installFilter === "favorites" ? [] : filtered.filter((g) => g.favorite)),
    [filtered, installFilter]
  );

  const installedGames = useMemo(
    () => filtered.filter((g) => g.isInstalled),
    [filtered]
  );

  const uninstalledGames = useMemo(
    () => filtered.filter((g) => !g.isInstalled),
    [filtered]
  );

  const showUninstalledExpanded =
    uninstalledOpen ||
    (searchQuery.trim().length > 0 && installedGames.length === 0 && uninstalledGames.length > 0);

  const isHomeActive = activeTab === "library" && !selectedGameId;
  const visibleUninstalled = uninstalledGames.slice(0, uninstalledLimit);
  const hiddenUninstalledCount = Math.max(0, uninstalledGames.length - visibleUninstalled.length);

  return (
    <aside className="w-[244px] shrink-0 flex flex-col h-full bg-[#131a22] border-r border-[#1e2936] select-none">
      {/* Steam-style Brand + Home Shortcut */}
      <div className="h-[50px] px-2.5 border-b border-[#1e2936] flex items-center gap-1.5 shrink-0">
        <button
          onClick={() => {
            setActiveTab("library");
            selectGame(null);
          }}
          className={`flex-1 h-8 px-2.5 rounded-[5px] flex items-center justify-between gap-2 text-left transition-colors cursor-pointer ${
            isHomeActive
              ? "bg-[#223346] text-[#ffffff] border border-[#324a63]"
              : "bg-[#17202a] hover:bg-[#1c2836] text-[#c7d6e6] border border-[#22303f]"
          }`}
        >
          <span className="flex items-center gap-2 min-w-0">
            <Home className={`w-3.5 h-3.5 shrink-0 ${isHomeActive ? "text-[#4da8e8]" : "text-[#7a92aa]"}`} />
            <span className="font-semibold text-[12.5px] tracking-wide truncate">Ana Sayfa</span>
          </span>
          <span className="text-[10.5px] font-medium px-1.5 py-0.5 rounded bg-[#0e141b]/80 text-[#8ea3b8]">
            {games.length}
          </span>
        </button>

        <img
          src="/app-logo.png"
          alt="GameLauncher"
          title="GameLauncher"
          className="w-8 h-8 rounded-[7px] shrink-0 select-none"
        />
      </div>

      {/* Steam-style Search & Ready-to-Play Quick Filter Bar */}
      <div className="p-2.5 space-y-2 border-b border-[#1e2936] bg-[#11171f]">
        <div className="flex items-center gap-1.5">
          <div className="relative flex-1 min-w-0">
            <Search className="w-3.5 h-3.5 absolute left-2.5 top-1/2 -translate-y-1/2 text-[#5f7489] pointer-events-none" />
            <input
              type="text"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="İsme göre ara..."
              className="w-full bg-[#0b1016] border border-[#202d3b] rounded-[4px] pl-7 pr-6 py-1.5 text-xs text-[#e6edf5] placeholder-[#5f7489] focus:outline-none focus:border-[#3898db]/75 transition-colors"
            />
            {searchQuery && (
              <button
                onClick={() => setSearchQuery("")}
                aria-label="Aramayı temizle"
                className="absolute right-2 top-1/2 -translate-y-1/2 text-[#5f7489] hover:text-[#e6edf5] cursor-pointer"
              >
                <X className="w-3.5 h-3.5" />
              </button>
            )}
          </div>

          {/* Steam "Ready to Play" (Installed Only) toggle */}
          <button
            type="button"
            onClick={() =>
              setInstallFilter(installFilter === "installed" ? "all" : "installed")
            }
            title={
              installFilter === "installed"
                ? "Sadece yüklü oyunlar gösteriliyor (Tümünü görmek için tıkla)"
                : "Sadece oynamaya hazır (yüklü) oyunları filtrele"
            }
            className={`h-[30px] w-[30px] rounded-[4px] border flex items-center justify-center transition-colors cursor-pointer shrink-0 ${
              installFilter === "installed"
                ? "bg-[#3898db]/20 border-[#3898db]/60 text-[#4da8e8]"
                : "bg-[#0b1016] border-[#202d3b] text-[#6c8299] hover:text-[#dce6f0] hover:bg-[#172029]"
            }`}
          >
            <PlayCircle className="w-4 h-4" />
          </button>

          {/* Favorites toggle */}
          <button
            type="button"
            onClick={() =>
              setInstallFilter(installFilter === "favorites" ? "all" : "favorites")
            }
            title="Sadece favorileri filtrele"
            className={`h-[30px] w-[30px] rounded-[4px] border flex items-center justify-center transition-colors cursor-pointer shrink-0 ${
              installFilter === "favorites"
                ? "bg-rose-500/20 border-rose-400/55 text-rose-400"
                : "bg-[#0b1016] border-[#202d3b] text-[#6c8299] hover:text-[#dce6f0] hover:bg-[#172029]"
            }`}
          >
            <Heart
              className={`w-3.5 h-3.5 ${installFilter === "favorites" ? "fill-current" : ""}`}
            />
          </button>
        </div>

        {/* Platform Filter Pills */}
        <div className="flex flex-wrap gap-1">
          {SOURCE_TABS.map((t) => {
            const active = sourceFilter === t.key;
            return (
              <button
                key={t.key}
                onClick={() => setSourceFilter(t.key)}
                className={`text-[10px] px-1.5 py-0.5 rounded font-medium transition-colors cursor-pointer ${
                  active
                    ? "bg-[#3898db]/20 text-[#4da8e8] border border-[#3898db]/40"
                    : "text-[#687e94] border border-transparent hover:text-[#a8bccf] hover:bg-[#172029]"
                }`}
              >
                {t.label}
              </button>
            );
          })}
        </div>
      </div>

      {/* Collapsible Steam-Style Game Tree */}
      <div className="flex-1 overflow-y-auto px-1.5 py-2 space-y-2">
        {filtered.length === 0 ? (
          <div className="px-3 py-8 text-center text-[11.5px] text-[#5f7489]">
            Filtreye uyan oyun bulunamadı.
          </div>
        ) : (
          <>
            {/* FAVORİLER Section */}
            {favoriteGames.length > 0 && (
              <div>
                <button
                  type="button"
                  onClick={() => setFavoritesOpen((v) => !v)}
                  className="w-full px-2 py-1 flex items-center gap-1.5 text-[10.5px] font-semibold tracking-wider text-[#9db4ca] hover:text-[#e6edf5] uppercase transition-colors cursor-pointer"
                >
                  <ChevronDown
                    className={`w-3 h-3 text-[#5f7489] transition-transform duration-150 ${
                      favoritesOpen ? "rotate-0" : "-rotate-90"
                    }`}
                  />
                  <span>FAVORİLER ({favoriteGames.length})</span>
                </button>
                {favoritesOpen && (
                  <div className="mt-0.5 space-y-0.5">
                    {favoriteGames.map((game) => (
                      <SidebarGameRow
                        key={`fav-${game.id}`}
                        game={game}
                        isSelected={selectedGameId === game.id || (!selectedGameId && previewedGameId === game.id)}
                        isRunning={runningGame?.gameId === game.id}
                        onPreview={handlePreviewFromSidebar}
                        onOpenDetail={selectGame}
                        onToggleFavorite={toggleFavorite}
                        onDelete={deleteGame}
                      />
                    ))}
                  </div>
                )}
              </div>
            )}

            {/* YÜKLÜ Section */}
            <div>
              <button
                type="button"
                onClick={() => setInstalledOpen((v) => !v)}
                className="w-full px-2 py-1 flex items-center gap-1.5 text-[10.5px] font-semibold tracking-wider text-[#9db4ca] hover:text-[#e6edf5] uppercase transition-colors cursor-pointer"
              >
                <ChevronDown
                  className={`w-3 h-3 text-[#5f7489] transition-transform duration-150 ${
                    installedOpen ? "rotate-0" : "-rotate-90"
                  }`}
                />
                <span>YÜKLÜ ({installedGames.length})</span>
              </button>

              {installedOpen && (
                <div className="mt-0.5 space-y-0.5">
                  {installedGames.length === 0 ? (
                    <div className="px-3 py-2 text-[11px] text-[#5f7489]">
                      Yüklü oyun yok
                    </div>
                  ) : (
                    installedGames.map((game) => (
                      <SidebarGameRow
                        key={game.id}
                        game={game}
                        isSelected={selectedGameId === game.id || (!selectedGameId && previewedGameId === game.id)}
                        isRunning={runningGame?.gameId === game.id}
                        onPreview={handlePreviewFromSidebar}
                        onOpenDetail={selectGame}
                        onToggleFavorite={toggleFavorite}
                        onDelete={deleteGame}
                      />
                    ))
                  )}
                </div>
              )}
            </div>

            {/* YÜKLÜ DEĞİL Section (Collapsed by default & progressively rendered for ultra-low RAM) */}
            {uninstalledGames.length > 0 && (
              <div className="pt-1 border-t border-[#1c2632]">
                <button
                  type="button"
                  onClick={() => setUninstalledOpen((v) => !v)}
                  className="w-full px-2 py-1 flex items-center gap-1.5 text-[10.5px] font-semibold tracking-wider text-[#687e94] hover:text-[#9db4ca] uppercase transition-colors cursor-pointer"
                >
                  <ChevronDown
                    className={`w-3 h-3 transition-transform duration-150 ${
                      showUninstalledExpanded ? "rotate-0" : "-rotate-90"
                    }`}
                  />
                  <span>YÜKLÜ DEĞİL ({uninstalledGames.length})</span>
                </button>

                {showUninstalledExpanded && (
                  <div className="mt-0.5 space-y-0.5">
                    {visibleUninstalled.map((game) => (
                      <SidebarGameRow
                        key={game.id}
                        game={game}
                        isSelected={selectedGameId === game.id || (!selectedGameId && previewedGameId === game.id)}
                        isRunning={runningGame?.gameId === game.id}
                        onPreview={handlePreviewFromSidebar}
                        onOpenDetail={selectGame}
                        onToggleFavorite={toggleFavorite}
                        onDelete={deleteGame}
                      />
                    ))}

                    {hiddenUninstalledCount > 0 && (
                      <button
                        type="button"
                        onClick={() => setUninstalledLimit((n) => n + 60)}
                        className="w-full mt-1 py-1.5 rounded text-[11px] font-medium text-[#4da8e8] hover:bg-[#1a2634] transition-colors cursor-pointer"
                      >
                        + Daha fazla göster ({hiddenUninstalledCount} oyun)
                      </button>
                    )}
                  </div>
                )}
              </div>
            )}
          </>
        )}
      </div>

      {/* Active Running Game Footer */}
      {runningGame && (
        <div className="px-3 py-2.5 border-t border-[#274520] bg-[#132016] flex items-center justify-between gap-2 shrink-0">
          <div className="min-w-0">
            <div className="text-[10px] uppercase tracking-wider font-semibold text-[#6db634]">
              Şu An Oynanıyor
            </div>
            <div className="text-xs font-medium text-[#e6edf5] truncate">
              {runningGame.title}
            </div>
          </div>
          <button
            onClick={() => stopTracking()}
            data-sound="remove"
            title="Süre Takibini Bitir"
            className="p-1.5 rounded bg-[#233d1b] hover:bg-[#2f5124] text-[#9de66a] transition-colors cursor-pointer shrink-0"
          >
            <Square className="w-3.5 h-3.5 fill-current" />
          </button>
        </div>
      )}
    </aside>
  );
}
