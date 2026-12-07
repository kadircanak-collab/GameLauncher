import { openUrl } from "@tauri-apps/plugin-opener";
import {
  ArrowLeft,
  Calendar,
  Clock,
  CloudDownload,
  ExternalLink,
  FolderOpen,
  HardDrive,
  Heart,
  Image as ImageIcon,
  Pencil,
  Play,
  RefreshCw,
  Sparkles,
  Square,
  Trash2,
  Trophy,
} from "lucide-react";
import { useEffect, useState } from "react";
import {
  formatBytes,
  formatHltbHours,
  formatPlaytime,
  formatRelativeDate,
  metacriticColorClass,
  resolveImageSrc,
  sourceBadgeClass,
  sourceLabel,
} from "../lib/format";
import { api } from "../lib/tauri";
import { useLauncherStore } from "../stores/useLauncherStore";
import type { GameRecord, PlaySession } from "../types/game";
import { ArtworkPickerModal } from "./ArtworkPickerModal";
import { EditGameModal } from "./EditGameModal";

interface Props {
  game: GameRecord;
}

export function GameDetail({ game }: Props) {
  const {
    selectGame,
    updateGame,
    deleteGame,
    enrichSingleGame,
    launchGame,
    openStorePage,
    stopTracking,
    runningGame,
    isEnriching,
    refreshGames,
    showToast,
  } = useLauncherStore();

  const [sessions, setSessions] = useState<PlaySession[]>([]);
  const [showEdit, setShowEdit] = useState(false);
  const [showArtworkPicker, setShowArtworkPicker] = useState(false);
  const [heroStage, setHeroStage] = useState<0 | 1 | 2>(0);
  const [logoStage, setLogoStage] = useState<0 | 1 | 2>(0);
  const [coverStage, setCoverStage] = useState<0 | 1 | 2>(0);
  const [recalcLoading, setRecalcLoading] = useState(false);
  const [autoEnrichedIds, setAutoEnrichedIds] = useState<Record<string, boolean>>({});

  const isRunning = runningGame?.gameId === game.id;

  // Only auto-enrich once if this game has NEVER been cached (`updatedAt === null`),
  // preventing repeated network traffic & re-renders on already-cached titles.
  useEffect(() => {
    if (!game.metadata.updatedAt && !autoEnrichedIds[game.id] && !isEnriching) {
      setAutoEnrichedIds((prev) => ({ ...prev, [game.id]: true }));
      api
        .enrichGameMetadata(game.id)
        .then(() => refreshGames())
        .catch(() => {});
    }
  }, [game.id, game.metadata.updatedAt, autoEnrichedIds, isEnriching, refreshGames]);

  useEffect(() => {
    setHeroStage(0);
    setLogoStage(0);
    setCoverStage(0);
    api
      .listPlaySessions(game.id)
      .then(setSessions)
      .catch(() => setSessions([]));
  }, [
    game.id,
    game.playtimeSeconds,
    game.metadata.heroLocalPath,
    game.metadata.coverLocalPath,
    game.metadata.logoLocalPath,
  ]);

  const pickSrc = (stage: 0 | 1 | 2, local: string | null, remote: string | null) => {
    if (stage === 0) return resolveImageSrc(local, remote);
    if (stage === 1) return remote;
    return null;
  };

  const heroSrc = pickSrc(heroStage, game.metadata.heroLocalPath, game.metadata.heroUrl);
  const coverSrc = pickSrc(coverStage, game.metadata.coverLocalPath, game.metadata.coverUrl);
  const logoSrc = pickSrc(logoStage, game.metadata.logoLocalPath, game.metadata.logoUrl);

  async function handleRecalcSize() {
    setRecalcLoading(true);
    try {
      await api.recalculateDiskSize(game.id);
      await refreshGames();
      showToast("success", "Disk boyutu yeniden hesaplandı.");
    } catch (err) {
      showToast("error", String(err));
    } finally {
      setRecalcLoading(false);
    }
  }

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
      showToast("info", "Bu oyun kurulu değil. Kurulum klasörünü düzenlemeden ekleyebilirsiniz.");
    }
  }

  return (
    <div className="h-full overflow-y-auto bg-[#0f1419] animate-view-in">
      {/* Moody Splash Art Banner fading seamlessly into #0f1419 */}
      <div className="relative h-[320px] w-full overflow-hidden bg-[#131920]">
        {heroSrc ? (
          <img
            src={heroSrc}
            alt={game.title}
            decoding="async"
            onError={() => setHeroStage((s) => (s < 2 ? ((s + 1) as 0 | 1 | 2) : 2))}
            className="w-full h-full object-cover object-center opacity-80 animate-backdrop-fade"
          />
        ) : coverSrc ? (
          <img
            src={coverSrc}
            alt={game.title}
            decoding="async"
            onError={() => setCoverStage((s) => (s < 2 ? ((s + 1) as 0 | 1 | 2) : 2))}
            className="w-full h-full object-cover object-center opacity-35"
          />
        ) : (
          <div className="w-full h-full bg-gradient-to-br from-[#1b2938] via-[#131c26] to-[#0f1419]" />
        )}

        {/* Calm Steam Deep Dusk Gradients */}
        <div className="absolute inset-0 bg-gradient-to-t from-[#0f1419] via-[#0f1419]/50 to-[#0f1419]/25" />
        <div className="absolute inset-0 bg-gradient-to-r from-[#0f1419]/85 via-[#0f1419]/30 to-transparent" />

        {/* Back button */}
        <button
          onClick={() => selectGame(null)}
          className="absolute top-4 left-6 px-3 py-1.5 rounded-md bg-[#121820]/80 hover:bg-[#172029] backdrop-blur-md border border-[#232f3d] text-xs font-medium text-[#d4e0ec] hover:text-[#e6edf5] flex items-center gap-1.5 transition-all active:scale-[0.98] cursor-pointer"
        >
          <ArrowLeft className="w-3.5 h-3.5" />
          Kütüphaneye Dön
        </button>

        {/* Bottom Hero Title / Floating Cover / Logo & Badges */}
        <div className="absolute bottom-6 left-6 right-6 flex items-end justify-between gap-6">
          <div className="flex items-end gap-5 min-w-0">
            {coverSrc && (
              <img
                src={coverSrc}
                alt={game.title}
                onError={() => setCoverStage((s) => (s < 2 ? ((s + 1) as 0 | 1 | 2) : 2))}
                className="hidden sm:block w-24 aspect-[2/3] rounded-lg object-cover border border-[#2a3848] shadow-2xl shrink-0"
              />
            )}

            <div className="min-w-0 space-y-2">
              <div className="flex flex-wrap items-center gap-2">
                <span
                  className={`px-2 py-0.5 text-[11px] font-semibold rounded border backdrop-blur-sm ${sourceBadgeClass(
                    game.source
                  )}`}
                >
                  {sourceLabel(game.source)}
                </span>
                <span
                  className={`px-2 py-0.5 text-[11px] font-medium rounded border backdrop-blur-sm ${
                    game.isInstalled
                      ? "bg-[#172029]/85 text-[#9de66a] border-[#2d4a26]"
                      : "bg-[#172029]/85 text-[#8ea3b8] border-[#232f3d]"
                  }`}
                >
                  {game.isInstalled ? "Bilgisayarda Yüklü" : "Yüklü Değil (Hesap Kütüphanesi)"}
                </span>
                {game.metadata.developer && (
                  <span className="text-xs text-[#8ea3b8]">{game.metadata.developer}</span>
                )}
                {game.metadata.releaseDate && (
                  <span className="text-xs text-[#5f7489] flex items-center gap-1">
                    <Calendar className="w-3 h-3" />
                    {game.metadata.releaseDate}
                  </span>
                )}
              </div>

              {logoSrc ? (
                <img
                  src={logoSrc}
                  alt={game.title}
                  onError={() => setLogoStage((s) => (s < 2 ? ((s + 1) as 0 | 1 | 2) : 2))}
                  className="max-h-20 max-w-md object-contain drop-shadow-[0_4px_16px_rgba(0,0,0,0.85)]"
                />
              ) : (
                <h1 className="text-3xl sm:text-4xl font-bold text-[#e6edf5] tracking-tight drop-shadow-lg truncate">
                  {game.title}
                </h1>
              )}

              {game.metadata.genres.length > 0 && (
                <div className="flex flex-wrap gap-1.5 pt-0.5">
                  {game.metadata.genres.slice(0, 5).map((genre) => (
                    <span
                      key={genre}
                      className="px-2 py-0.5 rounded bg-[#172029]/80 border border-[#232f3d] text-[11px] text-[#b8cadc]"
                    >
                      {genre}
                    </span>
                  ))}
                </div>
              )}
            </div>
          </div>
        </div>
      </div>

      {/* Action Bar */}
      <div className="bg-[#131920]/95 border-y border-[#1e2733] px-6 py-4 flex flex-wrap items-center justify-between gap-4">
        <div className="flex flex-wrap items-center gap-3">
          {isRunning ? (
            <button
              data-sound="remove"
              onClick={() => stopTracking()}
              className="px-7 py-2.5 rounded-md bg-rose-600/90 hover:bg-rose-500 text-white font-bold text-sm tracking-wide flex items-center gap-2 transition-all active:scale-[0.98] cursor-pointer"
            >
              <Square className="w-4 h-4 fill-current" />
              OYNANIYOR (DURDUR)
            </button>
          ) : game.isInstalled ? (
            <button
              data-sound="launch"
              onClick={() => launchGame(game.id)}
              className="px-8 py-2.5 rounded-md steam-play-btn text-white font-bold text-sm tracking-wide flex items-center gap-2 active:scale-[0.98] cursor-pointer"
            >
              <Play className="w-4 h-4 fill-current" />
              OYNA
            </button>
          ) : (
            <button
              onClick={handleStoreAction}
              className="px-7 py-2.5 rounded-md steam-install-btn text-white font-bold text-sm tracking-wide flex items-center gap-2 active:scale-[0.98] cursor-pointer"
            >
              <CloudDownload className="w-4 h-4" />
              YÜKLE / MAĞAZADA AÇ
            </button>
          )}

          {/* Calm inline stats */}
          <div className="hidden md:flex items-center gap-6 pl-4 border-l border-[#1e2733]">
            <div>
              <div className="text-[10.5px] uppercase tracking-wider text-[#5f7489] font-semibold">
                Oynanma Süresi
              </div>
              <div className="text-sm font-semibold text-[#e6edf5]">
                {formatPlaytime(game.playtimeSeconds)}
              </div>
            </div>
            <div>
              <div className="text-[10.5px] uppercase tracking-wider text-[#5f7489] font-semibold">
                Son Oynama
              </div>
              <div className="text-sm font-semibold text-[#c4d3e2]">
                {game.playtimeSeconds >= 60 && game.lastPlayedAt
                  ? formatRelativeDate(game.lastPlayedAt)
                  : "Hiç oynanmadı"}
              </div>
            </div>
            {game.isInstalled ? (
              <div>
                <div className="text-[10.5px] uppercase tracking-wider text-[#5f7489] font-semibold">
                  Disk Boyutu
                </div>
                <div className="text-sm font-semibold text-[#c4d3e2] flex items-center gap-1.5">
                  {formatBytes(game.diskSizeBytes)}
                  <button
                    onClick={handleRecalcSize}
                    disabled={recalcLoading}
                    title="Disk boyutunu yeniden hesapla"
                    className="text-[#5f7489] hover:text-[#4da8e8] transition-colors cursor-pointer"
                  >
                    <RefreshCw className={`w-3 h-3 ${recalcLoading ? "animate-spin" : ""}`} />
                  </button>
                </div>
              </div>
            ) : (
              <div>
                <div className="text-[10.5px] uppercase tracking-wider text-[#5f7489] font-semibold">
                  Gereken Alan (Tahmini)
                </div>
                <div className="text-sm font-semibold text-[#c4d3e2]">
                  {game.metadata.estimatedSizeBytes
                    ? `~${formatBytes(game.metadata.estimatedSizeBytes)}`
                    : "—"}
                </div>
              </div>
            )}
            <div className="hidden xl:block">
              <div className="text-[10.5px] uppercase tracking-wider text-[#5f7489] font-semibold">
                Metacritic
              </div>
              <div className="text-sm font-semibold text-[#c4d3e2]">
                {game.metadata.metacriticScore ?? "—"}
              </div>
            </div>
            <div className="hidden xl:block">
              <div className="text-[10.5px] uppercase tracking-wider text-[#5f7489] font-semibold">
                HLTB %100
              </div>
              <div className="text-sm font-semibold text-[#e5c068]">
                {formatHltbHours(game.metadata.hltbCompletionistHours)}
              </div>
            </div>
          </div>
        </div>

        {/* Utility buttons */}
        <div className="flex items-center gap-2">
          <button
            onClick={() => updateGame({ id: game.id, favorite: !game.favorite })}
            title={game.favorite ? "Favorilerden Çıkar" : "Favorilere Ekle"}
            className={`p-2 rounded-md border transition-all active:scale-[0.96] cursor-pointer ${
              game.favorite
                ? "bg-rose-500/15 border-rose-400/40 text-rose-400"
                : "bg-[#172029] hover:bg-[#1e2a36] border-[#232f3d] text-[#8ea3b8] hover:text-[#e6edf5]"
            }`}
          >
            <Heart className={`w-4 h-4 ${game.favorite ? "fill-current" : ""}`} />
          </button>

          <button
            onClick={() => setShowArtworkPicker(true)}
            title="Sıfır API ile farklı sürüm veya kapak/arka plan seç"
            className="px-3 py-2 rounded-md bg-[#172029] hover:bg-[#1e2a36] border border-[#232f3d] text-xs font-medium text-[#c5d5e6] flex items-center gap-1.5 transition-all active:scale-[0.98] cursor-pointer"
          >
            <ImageIcon className="w-3.5 h-3.5 text-[#3898db]" />
            Görsel Seç
          </button>

          <button
            disabled={isEnriching}
            onClick={() => enrichSingleGame(game.id)}
            title="Kapak, Splash Art, HowLongToBeat ve Metacritic verilerini yenile"
            className="px-3 py-2 rounded-md bg-[#172029] hover:bg-[#1e2a36] border border-[#232f3d] text-xs font-medium text-[#c5d5e6] flex items-center gap-1.5 transition-all active:scale-[0.98] cursor-pointer disabled:opacity-50"
          >
            <Sparkles className={`w-3.5 h-3.5 text-[#3898db] ${isEnriching ? "animate-spin" : ""}`} />
            Verileri Çek
          </button>

          {game.installPath && (
            <button
              onClick={handleOpenFolder}
              title="Kurulum klasörünü Explorer'da aç"
              className="p-2 rounded-md bg-[#172029] hover:bg-[#1e2a36] border border-[#232f3d] text-[#8ea3b8] hover:text-[#e6edf5] transition-all active:scale-[0.96] cursor-pointer"
            >
              <FolderOpen className="w-4 h-4" />
            </button>
          )}

          <button
            onClick={() => setShowEdit(true)}
            title="Oyun bilgilerini düzenle"
            className="p-2 rounded-md bg-[#172029] hover:bg-[#1e2a36] border border-[#232f3d] text-[#8ea3b8] hover:text-[#e6edf5] transition-all active:scale-[0.96] cursor-pointer"
          >
            <Pencil className="w-4 h-4" />
          </button>

          <button
            data-sound="remove"
            onClick={() => deleteGame(game.id)}
            title="Kütüphaneden kalıcı olarak kaldır"
            className="px-3 py-2 rounded-md bg-[#172029] hover:bg-rose-950/60 border border-[#232f3d] hover:border-rose-500/40 text-xs font-medium text-[#8ea3b8] hover:text-rose-300 flex items-center gap-1.5 transition-all active:scale-[0.98] cursor-pointer"
          >
            <Trash2 className="w-3.5 h-3.5" />
            Kaldır
          </button>
        </div>
      </div>

      {/* Main Content Grid */}
      <div className="p-6 max-w-6xl space-y-5">
        {/* Metacritic + HowLongToBeat Row */}
        <div className="grid grid-cols-1 lg:grid-cols-3 gap-4">
          {/* Metacritic Card */}
          <div className="bg-[#172029] border border-[#232f3d] rounded-lg p-5 flex items-center justify-between gap-4">
            <div className="space-y-1">
              <div className="text-[11px] uppercase tracking-wider text-[#5f7489] font-semibold">
                Metacritic Puanı
              </div>
              <div className="text-sm text-[#c4d3e2]">
                {game.metadata.metacriticScore != null
                  ? game.metadata.metacriticScore >= 75
                    ? "Genel Olarak Olumlu"
                    : game.metadata.metacriticScore >= 50
                      ? "Karışık / Ortalama"
                      : "Olumsuz İncelemeler"
                  : "Henüz veri çekilmedi"}
              </div>
              {game.metadata.metacriticUrl && (
                <button
                  onClick={() => openUrl(game.metadata.metacriticUrl!)}
                  className="text-xs text-[#3898db] hover:text-[#4da8e8] hover:underline inline-flex items-center gap-1 pt-1 cursor-pointer"
                >
                  Metacritic&apos;te Gör
                  <ExternalLink className="w-3 h-3" />
                </button>
              )}
            </div>
            <div
              className={`w-16 h-16 rounded-lg border flex items-center justify-center text-2xl font-bold shrink-0 ${metacriticColorClass(
                game.metadata.metacriticScore
              )}`}
            >
              {game.metadata.metacriticScore ?? "—"}
            </div>
          </div>

          {/* HowLongToBeat Card */}
          <div className="lg:col-span-2 bg-[#172029] border border-[#232f3d] rounded-lg p-5">
            <div className="flex items-center justify-between mb-3">
              <div className="flex items-center gap-2">
                <Trophy className="w-4 h-4 text-[#e5c068]" />
                <span className="text-[11px] uppercase tracking-wider text-[#5f7489] font-semibold">
                  HowLongToBeat Tamamlama Süreleri
                </span>
              </div>
              <button
                onClick={() =>
                  openUrl(
                    `https://howlongtobeat.com/?q=${encodeURIComponent(game.title)}`
                  )
                }
                className="text-xs text-[#3898db] hover:text-[#4da8e8] hover:underline inline-flex items-center gap-1 cursor-pointer"
              >
                HLTB&apos;de Ara
                <ExternalLink className="w-3 h-3" />
              </button>
            </div>

            <div className="grid grid-cols-3 gap-3">
              <div className="bg-[#0c1015] border border-[#202b38] rounded-md p-3 text-center">
                <div className="text-[11px] text-[#8ea3b8]">Ana Hikaye</div>
                <div className="text-lg font-bold text-[#e6edf5] mt-1">
                  {formatHltbHours(game.metadata.hltbMainHours)}
                </div>
              </div>
              <div className="bg-[#0c1015] border border-[#202b38] rounded-md p-3 text-center">
                <div className="text-[11px] text-[#8ea3b8]">Ana + Ekstralar</div>
                <div className="text-lg font-bold text-[#4da8e8] mt-1">
                  {formatHltbHours(game.metadata.hltbExtraHours)}
                </div>
              </div>
              <div className="bg-[#151510] border border-[#453a1e] rounded-md p-3 text-center">
                <div className="text-[11px] text-[#d9bc6c] font-medium">%100 Tamamlama</div>
                <div className="text-lg font-bold text-[#f2d06b] mt-1">
                  {formatHltbHours(game.metadata.hltbCompletionistHours)}
                </div>
              </div>
            </div>
          </div>
        </div>

        {/* Summary & Technical Path Details */}
        <div className="grid grid-cols-1 lg:grid-cols-3 gap-4">
          <div className="lg:col-span-2 bg-[#172029] border border-[#232f3d] rounded-lg p-5 space-y-2.5">
            <h2 className="text-[11px] uppercase tracking-wider text-[#5f7489] font-semibold">
              Oyun Hakkında
            </h2>
            <p className="text-sm text-[#c4d3e2] leading-relaxed">
              {game.metadata.summary ??
                'Henüz açıklama yok. Yukarıdaki "Verileri Çek" butonuna tıklayarak oyunun açıklamasını, kapak/splash görsellerini, HowLongToBeat ve Metacritic puanlarını otomatik çekebilirsin.'}
            </p>
          </div>

          <div className="bg-[#172029] border border-[#232f3d] rounded-lg p-5 space-y-3 text-xs">
            <h2 className="text-[11px] uppercase tracking-wider text-[#5f7489] font-semibold">
              Dosya & Kurulum Bilgisi
            </h2>
            <div className="space-y-2.5 text-[#8ea3b8]">
              <div>
                <span className="text-[#5f7489] block text-[11px]">Platform / ID</span>
                <span className="text-[#e6edf5] font-medium">
                  {sourceLabel(game.source)} {game.externalId ? `(#${game.externalId})` : ""}
                </span>
              </div>
              {game.installPath && (
                <div>
                  <span className="text-[#5f7489] block text-[11px]">Kurulum Klasörü</span>
                  <span className="text-[#c4d3e2] break-all font-mono text-[11px]">
                    {game.installPath}
                  </span>
                </div>
              )}
              {game.executablePath && (
                <div>
                  <span className="text-[#5f7489] block text-[11px]">Çalıştırılabilir Dosya</span>
                  <span className="text-[#c4d3e2] break-all font-mono text-[11px]">
                    {game.executablePath}
                  </span>
                </div>
              )}
              <div className="flex items-center gap-2 pt-1 text-[#c4d3e2]">
                <HardDrive className="w-3.5 h-3.5 text-[#3898db]" />
                <span>
                  {game.isInstalled
                    ? `Disk Boyutu: ${formatBytes(game.diskSizeBytes)}`
                    : `Gereken Alan (Tahmini): ${
                        game.metadata.estimatedSizeBytes
                          ? `~${formatBytes(game.metadata.estimatedSizeBytes)}`
                          : "Bilinmiyor"
                      }`}
                </span>
              </div>
            </div>
          </div>
        </div>

        {/* Recent Play Sessions */}
        {sessions.length > 0 && (
          <div className="bg-[#172029] border border-[#232f3d] rounded-lg p-5 space-y-3">
            <h2 className="text-[11px] uppercase tracking-wider text-[#5f7489] font-semibold flex items-center gap-1.5">
              <Clock className="w-3.5 h-3.5 text-[#6db634]" />
              Son Oynama Oturumları
            </h2>
            <div className="divide-y divide-[#202b38]">
              {sessions.slice(0, 6).map((s) => (
                <div
                  key={s.id}
                  className="py-2 flex items-center justify-between text-xs text-[#8ea3b8]"
                >
                  <span>{formatRelativeDate(s.startedAt)}</span>
                  <span className="font-semibold text-[#e6edf5]">
                    {formatPlaytime(s.durationSeconds)}
                  </span>
                </div>
              ))}
            </div>
          </div>
        )}
      </div>

      {showEdit && <EditGameModal game={game} onClose={() => setShowEdit(false)} />}
      {showArtworkPicker && (
        <ArtworkPickerModal game={game} onClose={() => setShowArtworkPicker(false)} />
      )}
    </div>
  );
}
