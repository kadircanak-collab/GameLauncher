import { open } from "@tauri-apps/plugin-dialog";
import {
  Check,
  FolderOpen,
  Image as ImageIcon,
  Loader2,
  Lock,
  Search,
  Sparkles,
  Unlock,
  X,
} from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { api } from "../lib/tauri";
import { useLauncherStore } from "../stores/useLauncherStore";
import type { ArtworkOption, GameRecord } from "../types/game";

interface Props {
  game: GameRecord;
  onClose: () => void;
}

function ArtworkCandidateCard({
  option,
  busy,
  onApplyAll,
  onApplyCoverOnly,
  onApplyHeroOnly,
}: {
  option: ArtworkOption;
  busy: boolean;
  onApplyAll: () => void;
  onApplyCoverOnly: () => void;
  onApplyHeroOnly: () => void;
}) {
  const [imgFailed, setImgFailed] = useState(false);
  const previewSrc = !imgFailed
    ? option.coverUrl ?? option.heroUrl
    : option.heroUrl ?? null;

  return (
    <div className="bg-[#111820] border border-[#22303f] hover:border-[#3898db]/70 rounded-lg overflow-hidden flex flex-col transition-all group">
      <div
        onClick={() => !busy && onApplyAll()}
        className="relative aspect-[2/3] bg-[#0b1016] overflow-hidden cursor-pointer"
      >
        {previewSrc ? (
          <img
            src={previewSrc}
            alt={option.title}
            loading="lazy"
            decoding="async"
            onError={() => setImgFailed(true)}
            className="w-full h-full object-cover group-hover:scale-[1.03] transition-transform duration-200"
          />
        ) : (
          <div className="w-full h-full flex items-center justify-center text-[#5f7489] text-xs px-2 text-center">
            Önizleme yok
          </div>
        )}

        {/* Top badges: Release year + Source */}
        <div className="absolute top-1.5 left-1.5 right-1.5 flex items-center justify-between gap-1 pointer-events-none">
          <span className="px-1.5 py-0.5 rounded bg-[#0c1117]/85 border border-white/10 text-[10px] font-semibold text-[#c5d6e8] backdrop-blur-sm">
            {option.source}
          </span>
          {option.releaseYear && (
            <span className="px-1.5 py-0.5 rounded bg-[#3898db]/90 text-white text-[10px] font-bold shadow">
              {option.releaseYear}
            </span>
          )}
        </div>

        {/* Hover overlay CTA */}
        <div className="absolute inset-0 bg-gradient-to-t from-[#0b1016]/95 via-[#0b1016]/40 to-transparent opacity-0 group-hover:opacity-100 transition-opacity flex flex-col justify-end p-2.5 gap-1.5">
          <button
            type="button"
            disabled={busy}
            onClick={(e) => {
              e.stopPropagation();
              onApplyAll();
            }}
            className="w-full py-1.5 rounded text-[11px] font-semibold steam-install-btn text-white flex items-center justify-center gap-1 cursor-pointer disabled:opacity-50"
          >
            <Check className="w-3.5 h-3.5" />
            Tümünü Uygula
          </button>
          <div className="flex gap-1">
            {option.coverUrl && (
              <button
                type="button"
                disabled={busy}
                onClick={(e) => {
                  e.stopPropagation();
                  onApplyCoverOnly();
                }}
                className="flex-1 py-1 rounded bg-[#172029]/95 hover:bg-[#223244] border border-[#2d3e50] text-[10px] text-[#c5d6e8] cursor-pointer disabled:opacity-50"
              >
                Sadece Kapak
              </button>
            )}
            {option.heroUrl && (
              <button
                type="button"
                disabled={busy}
                onClick={(e) => {
                  e.stopPropagation();
                  onApplyHeroOnly();
                }}
                className="flex-1 py-1 rounded bg-[#172029]/95 hover:bg-[#223244] border border-[#2d3e50] text-[10px] text-[#c5d6e8] cursor-pointer disabled:opacity-50"
              >
                Arka Plan
              </button>
            )}
          </div>
        </div>
      </div>

      <div className="p-2 space-y-1">
        <div
          title={option.title}
          className="text-[11.5px] font-semibold text-[#e6edf5] truncate leading-tight"
        >
          {option.title}
        </div>
        <div className="flex items-center gap-1.5 text-[10px] text-[#6d8299]">
          {option.coverUrl && <span>Kapak</span>}
          {option.heroUrl && <span>• Banner</span>}
          {option.logoUrl && <span>• Logo</span>}
        </div>
      </div>
    </div>
  );
}

export function ArtworkPickerModal({ game, onClose }: Props) {
  const { upsertLocalGame, showToast } = useLauncherStore();

  const [query, setQuery] = useState(game.title);
  const [options, setOptions] = useState<ArtworkOption[]>([]);
  const [loading, setLoading] = useState(false);
  const [applying, setApplying] = useState(false);

  const runSearch = useCallback(
    async (term: string) => {
      const clean = term.trim();
      if (clean.length < 2) return;
      setLoading(true);
      try {
        const res = await api.searchGameArtwork(clean);
        setOptions(res);
      } catch (err) {
        showToast("error", `Görsel arama hatası: ${String(err)}`);
      } finally {
        setLoading(false);
      }
    },
    [showToast]
  );

  useEffect(() => {
    runSearch(game.title);
  }, [game.title, runSearch]);

  async function applyOption(
    opt: ArtworkOption,
    mode: "all" | "cover" | "hero"
  ) {
    setApplying(true);
    try {
      const updated = await api.applyGameArtwork({
        gameId: game.id,
        coverUrl: mode === "hero" ? null : opt.coverUrl,
        heroUrl: mode === "cover" ? null : opt.heroUrl,
        logoUrl: mode === "all" ? opt.logoUrl : null,
        lock: true,
      });
      upsertLocalGame(updated);
      showToast(
        "success",
        `"${opt.title}"${opt.releaseYear ? ` (${opt.releaseYear})` : ""} görseli uygulandı ve kilitlendi.`
      );
      onClose();
    } catch (err) {
      showToast("error", `Görsel uygulanamadı: ${String(err)}`);
    } finally {
      setApplying(false);
    }
  }

  async function pickLocalImage(kind: "cover" | "hero") {
    const selected = await open({
      multiple: false,
      title: kind === "cover" ? "Kapak görseli seç (2:3)" : "Arka plan görseli seç (16:9)",
      filters: [{ name: "Görsel", extensions: ["png", "jpg", "jpeg", "webp"] }],
    });
    if (typeof selected !== "string") return;

    setApplying(true);
    try {
      const updated = await api.applyGameArtwork({
        gameId: game.id,
        coverFilePath: kind === "cover" ? selected : null,
        heroFilePath: kind === "hero" ? selected : null,
        lock: true,
      });
      upsertLocalGame(updated);
      showToast(
        "success",
        kind === "cover"
          ? "Özel kapak görseli uygulandı ve kilitlendi."
          : "Özel arka plan görseli uygulandı ve kilitlendi."
      );
      onClose();
    } catch (err) {
      showToast("error", `Yerel görsel uygulanamadı: ${String(err)}`);
    } finally {
      setApplying(false);
    }
  }

  async function handleUnlockAndRefresh() {
    setApplying(true);
    try {
      const updated = await api.unlockAndRefreshArtwork(game.id);
      upsertLocalGame(updated);
      showToast("success", "Görsel kilidi kaldırıldı ve otomatik olarak yenilendi.");
      onClose();
    } catch (err) {
      showToast("error", `Yenileme hatası: ${String(err)}`);
    } finally {
      setApplying(false);
    }
  }

  return (
    <div className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4">
      <div className="bg-[#172029] border border-[#232f3d] rounded-lg w-full max-w-4xl max-h-[88vh] flex flex-col shadow-2xl overflow-hidden animate-modal-in">
        {/* Header */}
        <div className="px-5 py-4 bg-[#121820] border-b border-[#1e2733] flex items-center justify-between gap-3">
          <div className="flex items-center gap-2 min-w-0">
            <ImageIcon className="w-4 h-4 text-[#3898db] shrink-0" />
            <h3 className="font-bold text-[#e6edf5] text-sm truncate">
              Görsel &amp; Sürüm Seç — {game.title}
            </h3>
            {game.metadata.artworkLocked && (
              <span className="px-2 py-0.5 rounded bg-[#5ba32b]/15 border border-[#5ba32b]/40 text-[10.5px] font-semibold text-[#9de66a] flex items-center gap-1 shrink-0">
                <Lock className="w-2.5 h-2.5" />
                Kilitli
              </span>
            )}
          </div>
          <button
            onClick={onClose}
            aria-label="Pencereyi kapat"
            className="text-[#8ea3b8] hover:text-[#e6edf5] cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Search Bar */}
        <form
          onSubmit={(e) => {
            e.preventDefault();
            runSearch(query);
          }}
          className="px-5 py-3 bg-[#131a22] border-b border-[#1e2733] flex flex-wrap items-center gap-2"
        >
          <div className="relative flex-1 min-w-[220px]">
            <Search className="w-3.5 h-3.5 absolute left-3 top-1/2 -translate-y-1/2 text-[#5f7489]" />
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Oyun adı veya yıl yaz (ör. Resident Evil 4 2023, Dead Space)..."
              className="w-full bg-[#0c1015] border border-[#202b38] rounded-md pl-8 pr-3 py-2 text-xs text-[#e6edf5] placeholder-[#5f7489] focus:outline-none focus:border-[#3898db]"
            />
          </div>
          <button
            type="submit"
            disabled={loading || applying}
            className="px-4 py-2 rounded-md text-xs font-semibold steam-install-btn text-white flex items-center gap-1.5 cursor-pointer disabled:opacity-50"
          >
            {loading ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin" />
            ) : (
              <Search className="w-3.5 h-3.5" />
            )}
            Ara
          </button>
          <span className="text-[11px] text-[#6d8299]">
            API anahtarı gerekmez • Steam, GOG, Microsoft Store ve Wikipedia taranır
          </span>
        </form>

        {/* Results Grid */}
        <div className="flex-1 overflow-y-auto p-5">
          {loading ? (
            <div className="py-16 flex flex-col items-center justify-center gap-3 text-xs text-[#8ea3b8]">
              <Loader2 className="w-6 h-6 text-[#3898db] animate-spin" />
              <span>Tüm kataloglardan sürümler ve görseller aranıyor...</span>
            </div>
          ) : options.length === 0 ? (
            <div className="py-16 text-center space-y-2">
              <Sparkles className="w-6 h-6 text-[#5f7489] mx-auto" />
              <div className="text-xs text-[#8ea3b8]">
                Bu arama için görsel bulunamadı. Farklı bir başlık veya çıkış yılı ekleyerek tekrar dene.
              </div>
            </div>
          ) : (
            <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 gap-3.5">
              {options.map((opt) => (
                <ArtworkCandidateCard
                  key={opt.id}
                  option={opt}
                  busy={applying}
                  onApplyAll={() => applyOption(opt, "all")}
                  onApplyCoverOnly={() => applyOption(opt, "cover")}
                  onApplyHeroOnly={() => applyOption(opt, "hero")}
                />
              ))}
            </div>
          )}
        </div>

        {/* Footer Actions */}
        <div className="px-5 py-3 bg-[#121820] border-t border-[#1e2733] flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              disabled={applying}
              onClick={() => pickLocalImage("cover")}
              className="px-3 py-1.5 rounded-md text-xs font-medium bg-[#172029] hover:bg-[#1e2a36] border border-[#232f3d] text-[#c5d5e6] flex items-center gap-1.5 cursor-pointer disabled:opacity-50"
            >
              <FolderOpen className="w-3.5 h-3.5 text-[#3898db]" />
              PC&apos;den Kapak Seç
            </button>
            <button
              type="button"
              disabled={applying}
              onClick={() => pickLocalImage("hero")}
              className="px-3 py-1.5 rounded-md text-xs font-medium bg-[#172029] hover:bg-[#1e2a36] border border-[#232f3d] text-[#c5d5e6] flex items-center gap-1.5 cursor-pointer disabled:opacity-50"
            >
              <FolderOpen className="w-3.5 h-3.5 text-[#3898db]" />
              PC&apos;den Arka Plan Seç
            </button>
          </div>

          <div className="flex items-center gap-2">
            {game.metadata.artworkLocked && (
              <button
                type="button"
                disabled={applying}
                onClick={handleUnlockAndRefresh}
                className="px-3 py-1.5 rounded-md text-xs font-medium bg-[#172029] hover:bg-[#1e2a36] border border-[#232f3d] text-[#9de66a] flex items-center gap-1.5 cursor-pointer disabled:opacity-50"
              >
                <Unlock className="w-3.5 h-3.5" />
                Kilidi Kaldır &amp; Yenile
              </button>
            )}
            <button
              type="button"
              onClick={onClose}
              className="px-4 py-1.5 rounded-md text-xs font-medium bg-[#131920] hover:bg-[#1e2a36] border border-[#232f3d] text-[#8ea3b8] hover:text-[#e6edf5] cursor-pointer"
            >
              Kapat
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
