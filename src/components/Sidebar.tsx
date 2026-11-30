import {
  ChevronDown,
  Gamepad2,
  Heart,
  Search,
  Square,
  Trash2,
  X,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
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
  { key: "custom", label: "Harici" },
];

function SidebarCoverThumb({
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
        className={`w-5 h-6 rounded-[3px] overflow-hidden border border-[#232f3d] bg-[#172029] ${
          !game.isInstalled ? "opacity-65 group-hover:opacity-95" : ""
        }`}
      >
        {coverSrc ? (
          <img
            src={coverSrc}
            alt={game.title}
            loading="lazy"
            onError={handleImgError}
            className={`w-full h-full object-cover ${
              !game.isInstalled ? "grayscale-[45%] group-hover:grayscale-0" : ""
            }`}
          />
        ) : (
          <div className="w-full h-full flex items-center justify-center bg-[#182330] text-[8px] font-bold tracking-tighter text-[#7a92aa]">
            {monogram}
          </div>
        )}
      </div>

      {isRunning && (
        <span
          title="Şu an oynanıyor"
          className="absolute -bottom-0.5 -right-0.5 w-2 h-2 rounded-full bg-[#6db634] border border-[#131920] shadow-[0_0_6px_#6db634] animate-pulse"
        />
      )}
    </div>
  );
}

export function Sidebar() {
  const {
    games,
    selectedGameId,
    selectGame,
    setHoveredGameId,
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

  const [installedOpen, setInstalledOpen] = useState(true);
  const [uninstalledOpen, setUninstalledOpen] = useState(false);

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

  function renderGameRow(game: GameRecord) {
    const isSelected = selectedGameId === game.id;
    const isRunning = runningGame?.gameId === game.id;

    return (
      <div
        key={game.id}
        role="button"
        tabIndex={0}
        onClick={() => selectGame(game.id)}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            selectGame(game.id);
          }
        }}
        onMouseEnter={() => {
          soundEngine.playHover();
          setHoveredGameId(game.id);
        }}
        className={`relative h-8 px-2.5 flex items-center gap-2 text-left rounded transition-all duration-150 spring-transition active:scale-[0.985] cursor-pointer group ${
          isSelected
            ? "bg-[#1e2a38] text-[#e6edf5]"
            : "text-[#c4d3e2] hover:bg-[#19232e] hover:text-[#e6edf5]"
        }`}
      >
        {isSelected && (
          <span className="absolute left-0 top-1 bottom-1 w-[2px] rounded-r bg-[#3898db]" />
        )}

        <SidebarCoverThumb game={game} isRunning={isRunning} />

        <span
          className={`flex-1 min-w-0 truncate text-[12px] leading-none ${
            isRunning
              ? "text-[#8be04e] font-medium"
              : game.isInstalled
                ? isSelected
                  ? "text-[#e6edf5] font-medium"
                  : "text-[#d4e0ec]"
                : "text-[#6f859b] group-hover:text-[#a8bccf]"
          }`}
        >
          {game.title}
        </span>

        {game.favorite && (
          <Heart className="w-2.5 h-2.5 text-rose-400/80 fill-rose-400/80 shrink-0 group-hover:hidden" />
        )}

        <button
          type="button"
          data-sound="remove"
          title={`"${game.title}" oyununu listeden kaldır`}
          onClick={(e) => {
            e.stopPropagation();
            deleteGame(game.id);
          }}
          className="opacity-0 group-hover:opacity-100 focus:opacity-100 p-1 rounded text-[#5f7489] hover:text-rose-400 hover:bg-rose-500/15 transition-all duration-150 shrink-0 cursor-pointer active:scale-90"
        >
          <Trash2 className="w-3 h-3" />
        </button>
      </div>
    );
  }

  return (
    <aside className="w-[232px] shrink-0 flex flex-col h-full bg-[#131920] border-r border-[#1e2733] select-none">
      {/* Compact Brand Header */}
      <button
        onClick={() => selectGame(null)}
        className="h-[50px] px-3.5 border-b border-[#1e2733] flex items-center gap-2.5 text-left hover:bg-[#172029] transition-colors duration-150 active:scale-[0.99] cursor-pointer shrink-0"
      >
        <div className="w-6 h-6 rounded-md bg-[#1a2836] border border-[#2a3b4e] flex items-center justify-center shrink-0">
          <Gamepad2 className="w-3.5 h-3.5 text-[#3898db]" />
        </div>
        <span className="font-semibold text-[13px] tracking-wide text-[#e6edf5] truncate">
          GameLauncher
        </span>
      </button>

      {/* Search & Subtle Filter Controls */}
      <div className="p-2.5 space-y-2 border-b border-[#1e2733]">
        <div className="relative">
          <Search className="w-3.5 h-3.5 absolute right-2.5 top-1/2 -translate-y-1/2 text-[#5f7489] pointer-events-none" />
          <input
            type="text"
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
            placeholder="Ara..."
            className="w-full bg-[#0c1015] border border-[#202b38] rounded-md pl-2.5 pr-7 py-1.5 text-xs text-[#e6edf5] placeholder-[#5f7489] focus:outline-none focus:border-[#3898db]/70 transition-colors"
          />
          {searchQuery && (
            <button
              onClick={() => setSearchQuery("")}
              aria-label="Aramayı temizle"
              className="absolute right-2 top-1/2 -translate-y-1/2 text-[#5f7489] hover:text-[#e6edf5] cursor-pointer bg-[#0c1015] pl-0.5"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          )}
        </div>

        {/* Compact Tümü / Favori Toggle */}
        <div className="grid grid-cols-2 gap-1">
          <button
            onClick={() => setInstallFilter("all")}
            className={`py-1 rounded text-[11px] font-medium transition-colors duration-150 active:scale-[0.97] cursor-pointer ${
              installFilter !== "favorites"
                ? "bg-[#1d2a38] text-[#e6edf5] border border-[#2d3f54]"
                : "bg-[#0c1015] text-[#8ea3b8] border border-transparent hover:text-[#e6edf5] hover:bg-[#172029]"
            }`}
          >
            Tümü
          </button>
          <button
            onClick={() => setInstallFilter("favorites")}
            className={`py-1 rounded text-[11px] font-medium transition-colors duration-150 active:scale-[0.97] cursor-pointer flex items-center justify-center gap-1 ${
              installFilter === "favorites"
                ? "bg-[#1d2a38] text-[#e6edf5] border border-[#2d3f54]"
                : "bg-[#0c1015] text-[#8ea3b8] border border-transparent hover:text-[#e6edf5] hover:bg-[#172029]"
            }`}
          >
            <Heart
              className={`w-3 h-3 ${
                installFilter === "favorites"
                  ? "text-rose-400 fill-rose-400"
                  : "text-[#5f7489]"
              }`}
            />
            Favori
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
                className={`text-[10px] px-1.5 py-0.5 rounded font-medium transition-colors duration-150 active:scale-[0.96] cursor-pointer ${
                  active
                    ? "bg-[#3898db]/20 text-[#4da8e8] border border-[#3898db]/35"
                    : "text-[#5f7489] border border-transparent hover:text-[#8ea3b8] hover:bg-[#172029]"
                }`}
              >
                {t.label}
              </button>
            );
          })}
        </div>
      </div>

      {/* Collapsible Library Sections */}
      <div className="flex-1 overflow-y-auto px-1.5 py-2 space-y-2">
        {filtered.length === 0 ? (
          <div className="px-3 py-8 text-center text-[11.5px] text-[#5f7489]">
            Filtreye uyan oyun bulunamadı.
          </div>
        ) : (
          <>
            {/* YÜKLÜ Section */}
            <div>
              <button
                type="button"
                onClick={() => setInstalledOpen((v) => !v)}
                className="w-full px-2 py-1 flex items-center gap-1.5 text-[10.5px] font-semibold tracking-wider text-[#8ea3b8] hover:text-[#e6edf5] uppercase transition-colors cursor-pointer"
              >
                <ChevronDown
                  className={`w-3 h-3 text-[#5f7489] transition-transform duration-200 ${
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
                    installedGames.map(renderGameRow)
                  )}
                </div>
              )}
            </div>

            {/* YÜKLÜ DEĞİL Section (Only shown when uninstalled games exist) */}
            {uninstalledGames.length > 0 && (
              <div className="pt-1 border-t border-[#1c2530]">
                <button
                  type="button"
                  onClick={() => setUninstalledOpen((v) => !v)}
                  className="w-full px-2 py-1 flex items-center gap-1.5 text-[10.5px] font-semibold tracking-wider text-[#5f7489] hover:text-[#8ea3b8] uppercase transition-colors cursor-pointer"
                >
                  <ChevronDown
                    className={`w-3 h-3 transition-transform duration-200 ${
                      showUninstalledExpanded ? "rotate-0" : "-rotate-90"
                    }`}
                  />
                  <span>YÜKLÜ DEĞİL ({uninstalledGames.length})</span>
                </button>

                {showUninstalledExpanded && (
                  <div className="mt-0.5 space-y-0.5">
                    {uninstalledGames.map(renderGameRow)}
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
            className="p-1.5 rounded bg-[#233d1b] hover:bg-[#2f5124] text-[#9de66a] transition-all active:scale-90 cursor-pointer shrink-0"
          >
            <Square className="w-3.5 h-3.5 fill-current" />
          </button>
        </div>
      )}
    </aside>
  );
}
