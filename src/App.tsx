import { listen } from "@tauri-apps/api/event";
import { AlertCircle, CheckCircle2, Info, X } from "lucide-react";
import { useEffect, useMemo } from "react";
import { GameDetail } from "./components/GameDetail";
import { GameGrid } from "./components/GameGrid";
import { ScannerView } from "./components/ScannerView";
import { SettingsView } from "./components/SettingsView";
import { Sidebar } from "./components/Sidebar";
import { TopBar } from "./components/TopBar";
import { UpdateModal } from "./components/UpdateModal";
import { installGlobalSoundListeners } from "./lib/sound";
import { useLauncherStore } from "./stores/useLauncherStore";
import type { GameRecord, RunningGameStatus, UpdateProgress } from "./types/game";

export function App() {
  const isTauriRuntime =
    typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

  const {
    games,
    activeTab,
    selectedGameId,
    toast,
    clearToast,
    bootstrap,
    quickSyncLibrary,
    setRunningGame,
    setUpdateProgress,
    upsertLocalGame,
    refreshGames,
    syncPlatformPlaytimes,
  } = useLauncherStore();

  useEffect(() => {
    const cleanup = installGlobalSoundListeners();
    return cleanup;
  }, []);

  useEffect(() => {
    if (!isTauriRuntime) return;
    bootstrap();

    const unlistenStart = listen<RunningGameStatus>("game-session-started", (ev) => {
      setRunningGame(ev.payload);
    });
    const unlistenEnd = listen<string>("game-session-ended", () => {
      setRunningGame(null);
      syncPlatformPlaytimes().finally(() => refreshGames());
    });
    const unlistenMeta = listen<GameRecord>("game-metadata-updated", (ev) => {
      upsertLocalGame(ev.payload);
    });
    const unlistenUpdate = listen<UpdateProgress>("update-download-progress", (ev) => {
      setUpdateProgress(ev.payload);
    });

    let lastFocusSync = Date.now();
    const handleWindowFocus = () => {
      const now = Date.now();
      if (now - lastFocusSync < 15_000) return;
      lastFocusSync = now;
      quickSyncLibrary().catch(() => {});
    };
    window.addEventListener("focus", handleWindowFocus);

    return () => {
      window.removeEventListener("focus", handleWindowFocus);
      unlistenStart.then((f) => f()).catch(() => {});
      unlistenEnd.then((f) => f()).catch(() => {});
      unlistenMeta.then((f) => f()).catch(() => {});
      unlistenUpdate.then((f) => f()).catch(() => {});
    };
  }, [isTauriRuntime, bootstrap, quickSyncLibrary, setRunningGame, setUpdateProgress, upsertLocalGame, refreshGames, syncPlatformPlaytimes]);

  const selectedGame = useMemo(
    () => games.find((g) => g.id === selectedGameId) ?? null,
    [games, selectedGameId]
  );

  return (
    <div className="h-screen w-screen flex overflow-hidden bg-[#0f1419] text-[#e6edf5]">
      <Sidebar />

      <div className="flex-1 flex flex-col min-w-0 h-full overflow-hidden">
        {!isTauriRuntime && (
          <div className="bg-amber-500/10 border-b border-amber-500/30 px-4 py-2 text-xs text-amber-200 flex items-center gap-2 shrink-0">
            <AlertCircle className="w-4 h-4 text-amber-400 shrink-0" />
            <span>
              Bu sayfa web tarayıcısında açıldı. Disk tarama, oyun başlatma ve hesap entegrasyonları
              yalnızca <strong>GameLauncher masaüstü penceresinde</strong> çalışır.
            </span>
          </div>
        )}

        <TopBar />

        <main className="flex-1 min-h-0 overflow-hidden relative bg-[#0f1419]">
          {activeTab === "library" &&
            (selectedGame ? (
              <GameDetail key={`detail-${selectedGame.id}`} game={selectedGame} />
            ) : (
              <GameGrid key="grid" />
            ))}
          {activeTab === "scanner" && <ScannerView key="scanner" />}
          {activeTab === "settings" && <SettingsView key="settings" />}
        </main>
      </div>

      {/* One-Click In-Place Update Modal */}
      <UpdateModal />

      {/* Floating Toast Notification */}
      {toast && (
        <div
          className={`fixed bottom-5 right-5 z-50 max-w-md px-4 py-3 rounded-lg border shadow-2xl backdrop-blur-md flex items-center gap-3 text-xs font-medium animate-toast-in ${
            toast.kind === "success"
              ? "bg-[#142319]/95 border-[#3f7a32]/70 text-[#c9f2be]"
              : toast.kind === "error"
                ? "bg-[#261519]/95 border-rose-500/50 text-rose-200"
                : "bg-[#172029]/95 border-[#3898db]/45 text-[#d7e5f2]"
          }`}
        >
          {toast.kind === "success" ? (
            <CheckCircle2 className="w-4 h-4 shrink-0 text-[#6db634]" />
          ) : toast.kind === "error" ? (
            <AlertCircle className="w-4 h-4 shrink-0 text-rose-400" />
          ) : (
            <Info className="w-4 h-4 shrink-0 text-[#4da8e8]" />
          )}
          <span className="flex-1 leading-snug">{toast.message}</span>
          <button
            onClick={clearToast}
            aria-label="Bildirimi kapat"
            className="text-[#8ea3b8] hover:text-[#e6edf5] cursor-pointer active:scale-90 transition-transform"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      )}
    </div>
  );
}

export default App;
