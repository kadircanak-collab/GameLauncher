import { openUrl } from "@tauri-apps/plugin-opener";
import { Download, ExternalLink, RefreshCw, ShieldCheck, Sparkles, X } from "lucide-react";
import { formatBytes } from "../lib/format";
import { useLauncherStore } from "../stores/useLauncherStore";

export function UpdateModal() {
  const {
    updateInfo,
    updateModalOpen,
    setUpdateModalOpen,
    isInstallingUpdate,
    updateProgress,
    installUpdate,
  } = useLauncherStore();

  if (!updateModalOpen || !updateInfo?.updateAvailable) return null;

  const downloadSize = updateInfo.supportsInPlace
    ? (updateInfo.binarySizeBytes ?? updateInfo.installerSizeBytes)
    : updateInfo.installerSizeBytes;

  const stageLabel =
    updateProgress?.stage === "verifying"
      ? "SHA-256 güvenlik doğrulaması yapılıyor..."
      : updateProgress?.stage === "applying"
        ? "Yeni sürüm uygulanıyor, uygulama yeniden başlatılıyor..."
        : updateProgress?.stage === "launching"
          ? "Doğrulandı! Sessiz güncelleme başlatılıyor..."
          : updateProgress
            ? `İndiriliyor (${formatBytes(updateProgress.downloadedBytes)} / ${formatBytes(updateProgress.totalBytes)})`
            : "Hazırlanıyor...";

  return (
    <div
      className="fixed inset-0 z-50 bg-black/70 flex items-center justify-center p-4"
      onClick={() => {
        if (!isInstallingUpdate) setUpdateModalOpen(false);
      }}
    >
      <div
        className="w-full max-w-lg rounded-xl bg-[#141c24] border border-[#263547] shadow-2xl overflow-hidden animate-modal-in"
        onClick={(e) => e.stopPropagation()}
      >
        {/* Header */}
        <div className="px-5 py-4 bg-[#10171f] border-b border-[#1f2c3b] flex items-center justify-between gap-3">
          <div className="flex items-center gap-2.5 min-w-0">
            <div className="w-8 h-8 rounded-lg bg-[#5ba32b]/20 border border-[#5ba32b]/45 flex items-center justify-center shrink-0">
              <Sparkles className="w-4 h-4 text-[#9de66a]" />
            </div>
            <div className="min-w-0">
              <h2 className="text-sm font-bold text-[#e6edf5] truncate">
                Yeni GameLauncher Sürümü Hazır
              </h2>
              <div className="text-[11px] text-[#8ea3b8] font-mono">
                v{updateInfo.currentVersion} →{" "}
                <span className="text-[#9de66a] font-semibold">v{updateInfo.latestVersion}</span>
              </div>
            </div>
          </div>

          {!isInstallingUpdate && (
            <button
              type="button"
              onClick={() => setUpdateModalOpen(false)}
              aria-label="Kapat"
              className="p-1.5 rounded-md text-[#6c8299] hover:text-[#e6edf5] hover:bg-[#1c2735] transition-colors cursor-pointer"
            >
              <X className="w-4 h-4" />
            </button>
          )}
        </div>

        {/* Body */}
        <div className="p-5 space-y-4">
          <div className="flex flex-wrap items-center gap-2 text-[11px]">
            <span className="px-2.5 py-1 rounded-md bg-[#5ba32b]/15 border border-[#5ba32b]/35 text-[#9de66a] font-semibold">
              {updateInfo.supportsInPlace
                ? "Kaldırmadan Yerinde Güncelleme"
                : "Sessiz Kurulum Güncellemesi"}
            </span>
            {updateInfo.checksumUrl && (
              <span className="px-2.5 py-1 rounded-md bg-[#3898db]/15 border border-[#3898db]/35 text-[#6ec0f5] font-medium inline-flex items-center gap-1">
                <ShieldCheck className="w-3.5 h-3.5" />
                SHA-256 Doğrulamalı
              </span>
            )}
            {downloadSize != null && (
              <span className="px-2.5 py-1 rounded-md bg-[#0d131a] border border-[#202d3b] text-[#8ea3b8]">
                {formatBytes(downloadSize)}
              </span>
            )}
          </div>

          <p className="text-xs text-[#a5b9cd] leading-relaxed">
            {updateInfo.supportsInPlace
              ? "Uygulama kaldırılmadan doğrudan güncellenir ve birkaç saniye içinde yeni sürümle otomatik olarak yeniden açılır. Tüm kütüphanen, hesapların ve ayarların korunur."
              : "Güncelleme sessiz modda kurulur; tüm kütüphanen, hesapların ve ayarların korunur."}
          </p>

          {updateInfo.releaseNotes.trim().length > 0 && (
            <div className="bg-[#0c1117] border border-[#1f2b38] rounded-lg p-3 max-h-40 overflow-y-auto">
              <div className="text-[10.5px] uppercase tracking-wider font-semibold text-[#687e94] mb-1.5">
                Sürüm Notları
              </div>
              <pre className="text-xs text-[#b8cadc] whitespace-pre-wrap font-sans leading-relaxed">
                {updateInfo.releaseNotes.trim()}
              </pre>
            </div>
          )}

          {isInstallingUpdate && updateProgress && (
            <div className="bg-[#0c1117] border border-[#202d3b] rounded-lg p-3.5 space-y-2">
              <div className="flex items-center justify-between text-xs text-[#d4e0ec]">
                <span className="flex items-center gap-2">
                  <RefreshCw className="w-3.5 h-3.5 text-[#3898db] animate-spin shrink-0" />
                  {stageLabel}
                </span>
                <span className="font-mono font-semibold text-[#4da8e8]">
                  %{updateProgress.percent}
                </span>
              </div>
              <div className="w-full h-2 rounded-full bg-[#172029] overflow-hidden">
                <div
                  className="h-full bg-[#5ba32b] transition-all duration-200"
                  style={{ width: `${updateProgress.percent}%` }}
                />
              </div>
            </div>
          )}
        </div>

        {/* Footer */}
        <div className="px-5 py-3.5 bg-[#10171f] border-t border-[#1f2c3b] flex flex-wrap items-center justify-between gap-2">
          <button
            type="button"
            onClick={() => openUrl(updateInfo.releaseUrl)}
            className="text-xs text-[#4da8e8] hover:underline inline-flex items-center gap-1 cursor-pointer"
          >
            GitHub&apos;da İncele
            <ExternalLink className="w-3 h-3" />
          </button>

          <div className="flex items-center gap-2">
            {!isInstallingUpdate && (
              <button
                type="button"
                onClick={() => setUpdateModalOpen(false)}
                className="px-3.5 py-2 rounded-md text-xs font-medium bg-[#172029] hover:bg-[#1e2a36] text-[#b8cadc] border border-[#253344] transition-colors cursor-pointer"
              >
                Sonra
              </button>
            )}

            <button
              type="button"
              disabled={isInstallingUpdate}
              onClick={() => installUpdate()}
              className="px-4 py-2 rounded-md text-xs font-bold steam-play-btn text-white flex items-center gap-1.5 active:scale-[0.98] disabled:opacity-60 cursor-pointer"
            >
              <Download className="w-3.5 h-3.5" />
              {isInstallingUpdate
                ? "Güncelleniyor..."
                : "Şimdi Güncelle ve Yeniden Başlat"}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
