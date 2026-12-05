import { Clock, Cloud, HardDrive, Heart, Play, Trash2, Trophy } from "lucide-react";
import { memo, useEffect, useState } from "react";
import {
  formatBytes,
  formatHltbHours,
  formatPlaytime,
  metacriticColorClass,
  resolveImageSrc,
  sourceBadgeClass,
  sourceLabel,
} from "../lib/format";
import { soundEngine } from "../lib/sound";
import type { GameRecord } from "../types/game";

interface Props {
  game: GameRecord;
  index: number;
  isFeatured: boolean;
  onPreview: (id: string) => void;
  onOpenDetail: (id: string) => void;
  onToggleFavorite: (id: string) => void;
  onDelete: (id: string) => void;
  onPlay?: (id: string) => void;
}

export const GameCard = memo(function GameCard({
  game,
  index,
  isFeatured,
  onPreview,
  onOpenDetail,
  onToggleFavorite,
  onDelete,
  onPlay,
}: Props) {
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
      style={index < 18 ? { animationDelay: `${index * 16}ms` } : undefined}
      className={`card-perf group relative aspect-[2/3] w-full rounded-lg overflow-hidden bg-[#172029] border transition-transform duration-200 spring-transition hover:-translate-y-1 active:scale-[0.98] steam-card-shadow text-left cursor-pointer focus:outline-none focus:ring-1 focus:ring-[#3898db] select-none ${
        index < 18 ? "animate-card-in" : ""
      } ${
        isFeatured
          ? "border-[#3898db] ring-1 ring-[#3898db]/60"
          : "border-[#222f3d] hover:border-[#3898db]/60"
      } ${!game.isInstalled ? "opacity-80 hover:opacity-100" : ""}`}
    >
      {/* Cover Art */}
      {coverSrc ? (
        <img
          src={coverSrc}
          alt={game.title}
          loading="lazy"
          decoding="async"
          onError={handleImgError}
          className={`w-full h-full object-cover transition-transform duration-300 spring-transition group-hover:scale-[1.03] ${
            !game.isInstalled ? "grayscale-[35%] group-hover:grayscale-0" : ""
          }`}
        />
      ) : (
        <div className="w-full h-full bg-gradient-to-br from-[#1b2735] via-[#131c26] to-[#0d131a] p-4 flex flex-col justify-center items-center text-center">
          <span className="text-2xl font-black tracking-tight text-[#394d63] uppercase mb-2">
            {game.title.slice(0, 2)}
          </span>
          <span className="text-xs font-semibold text-[#b8cadc] line-clamp-3">
            {game.title}
          </span>
        </div>
      )}

      {/* Top Overlay Badges + 1-Click Favorite & Remove */}
      <div className="absolute top-2 left-2 right-2 z-20 flex items-start justify-between gap-1">
        <span
          className={`px-1.5 py-0.5 text-[10px] font-semibold rounded border bg-[#0c1118]/90 pointer-events-none ${sourceBadgeClass(
            game.source
          )}`}
        >
          {sourceLabel(game.source)}
        </span>

        <div className="flex items-center gap-1">
          {game.metadata.metacriticScore != null && (
            <span
              className={`px-1.5 py-0.5 text-[10px] font-bold rounded border bg-[#0c1118]/90 pointer-events-none ${metacriticColorClass(
                game.metadata.metacriticScore
              )}`}
            >
              {game.metadata.metacriticScore}
            </span>
          )}
          <button
            type="button"
            title={game.favorite ? "Favorilerden çıkar" : "Favorilere ekle"}
            onClick={(e) => {
              e.stopPropagation();
              onToggleFavorite(game.id);
            }}
            onDoubleClick={(e) => e.stopPropagation()}
            className={`p-1 rounded border transition-all duration-150 cursor-pointer active:scale-90 ${
              game.favorite
                ? "bg-[#1a1016]/95 border-rose-400/50 text-rose-400 opacity-100"
                : "opacity-0 group-hover:opacity-100 focus:opacity-100 bg-[#0c1015]/95 border-[#232f3d] text-[#8ea3b8] hover:text-rose-400 hover:border-rose-400/50"
            }`}
          >
            <Heart className={`w-3 h-3 ${game.favorite ? "fill-current" : ""}`} />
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
            className="opacity-0 group-hover:opacity-100 focus:opacity-100 p-1 rounded bg-[#0c1015]/95 hover:bg-rose-950 border border-[#232f3d] hover:border-rose-500/50 text-[#8ea3b8] hover:text-rose-300 transition-opacity duration-150 cursor-pointer active:scale-90"
          >
            <Trash2 className="w-3 h-3" />
          </button>
        </div>
      </div>

      {/* Steam-style Instant Play Hover Button on Installed Cards */}
      {game.isInstalled && onPlay && (
        <button
          type="button"
          data-sound="launch"
          title={`"${game.title}" oyununu başlat`}
          onClick={(e) => {
            e.stopPropagation();
            onPlay(game.id);
          }}
          onDoubleClick={(e) => e.stopPropagation()}
          className="opacity-0 group-hover:opacity-100 focus:opacity-100 absolute right-2.5 bottom-14 z-20 w-9 h-9 rounded-full steam-play-btn text-white flex items-center justify-center shadow-lg transition-all duration-150 cursor-pointer active:scale-90"
        >
          <Play className="w-4 h-4 fill-current translate-x-[1px]" />
        </button>
      )}

      {/* Bottom Gradient Metadata */}
      <div className="absolute inset-x-0 bottom-0 z-10 bg-gradient-to-t from-[#0b1015] via-[#0b1015]/90 to-transparent pt-12 pb-2.5 px-2.5 pointer-events-none">
        <div className="text-[12.5px] font-semibold text-[#e6edf5] truncate leading-snug">
          {game.title}
        </div>
        <div className="mt-1 flex items-center justify-between gap-1 text-[10.5px] text-[#8ea3b8]">
          <span className="flex items-center gap-1 truncate">
            {game.isInstalled ? (
              <>
                <HardDrive className="w-3 h-3 text-[#3898db] shrink-0" />
                {formatBytes(game.diskSizeBytes)}
              </>
            ) : (
              <span
                title={
                  game.metadata.estimatedSizeBytes
                    ? "Tahmini kurulum boyutu (yüklü değil)"
                    : "Bilgisayarda yüklü değil"
                }
                className="flex items-center gap-1 truncate"
              >
                <Cloud className="w-3 h-3 text-[#5f7489] shrink-0" />
                {game.metadata.estimatedSizeBytes
                  ? `~${formatBytes(game.metadata.estimatedSizeBytes)}`
                  : "Yüklü Değil"}
              </span>
            )}
          </span>

          {game.playtimeSeconds > 0 ? (
            <span className="flex items-center gap-1 shrink-0 text-[#b8cadc]">
              <Clock className="w-3 h-3 text-[#6db634]" />
              {formatPlaytime(game.playtimeSeconds)}
            </span>
          ) : game.metadata.hltbCompletionistHours ? (
            <span
              title="HowLongToBeat %100 Süresi"
              className="flex items-center gap-1 shrink-0 text-[#e5c068]"
            >
              <Trophy className="w-3 h-3" />
              {formatHltbHours(game.metadata.hltbCompletionistHours)}
            </span>
          ) : null}
        </div>
      </div>
    </div>
  );
});
