import { open } from "@tauri-apps/plugin-dialog";
import {
  Check,
  Cpu,
  FolderPlus,
  HardDrive,
  Radar,
  ShieldCheck,
  X,
} from "lucide-react";
import { useEffect, useState } from "react";
import { formatBytes } from "../lib/format";
import { api } from "../lib/tauri";
import { useLauncherStore } from "../stores/useLauncherStore";

export function ScannerView() {
  const {
    drives,
    candidates,
    isScanning,
    lastScanSummary,
    runScan,
    approveCandidate,
    ignoreCandidate,
    refreshGames,
    showToast,
  } = useLauncherStore();

  const [selectedDrives, setSelectedDrives] = useState<string[]>([]);
  const [includeThirdParty, setIncludeThirdParty] = useState(true);
  const [editedTitles, setEditedTitles] = useState<Record<string, string>>({});

  useEffect(() => {
    if (drives.length > 0 && selectedDrives.length === 0) {
      setSelectedDrives(drives);
    }
  }, [drives, selectedDrives.length]);

  function toggleDrive(drive: string) {
    setSelectedDrives((prev) =>
      prev.includes(drive) ? prev.filter((d) => d !== drive) : [...prev, drive]
    );
  }

  async function handleManualAdd() {
    const selected = await open({
      multiple: false,
      title: "Oyun .exe dosyasını seç",
      filters: [{ name: "Oyun Çalıştırılabilir", extensions: ["exe"] }],
    });
    if (typeof selected !== "string") return;

    const parts = selected.split(/[\\/]/);
    const parentFolder = parts.length >= 2 ? parts[parts.length - 2] : "Özel Oyun";
    try {
      const added = await api.addCustomGame(parentFolder, selected);
      await refreshGames();
      showToast("success", `"${added.title}" manuel olarak eklendi.`);
      api.enrichGameMetadata(added.id).then(() => refreshGames()).catch(() => {});
    } catch (err) {
      showToast("error", `Ekleme hatası: ${String(err)}`);
    }
  }

  return (
    <div className="h-full overflow-y-auto bg-[#0f1419] p-6 max-w-6xl space-y-6 animate-view-in">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-lg font-bold text-[#e6edf5]">Akıllı Oyun Tarama Merkezi</h1>
          <p className="text-xs text-[#8ea3b8] mt-1">
            Steam, Epic Games, GOG, Xbox, Riot, Ubisoft, EA, Battle.net ve Battlestate kütüphaneleri
            doğrudan okunur; 3. parti / DRM-free oyunlar oyun motoru ve SDK parmak izleriyle tespit
            edilir.
          </p>
        </div>

        <button
          onClick={handleManualAdd}
          className="px-4 py-2 rounded-md text-xs font-semibold bg-[#172029] hover:bg-[#1e2a36] text-[#d4e0ec] border border-[#232f3d] flex items-center gap-2 transition-all active:scale-[0.98] cursor-pointer"
        >
          <FolderPlus className="w-4 h-4 text-[#3898db]" />
          Manuel Oyun Ekle (.exe)
        </button>
      </div>

      {/* Scan Control Card */}
      <div className="bg-[#172029] border border-[#232f3d] rounded-lg p-5 space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div className="space-y-2">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-[#5f7489]">
              Taranacak Disk Sürücüleri
            </div>
            <div className="flex flex-wrap gap-2">
              {drives.map((drive) => {
                const active = selectedDrives.includes(drive);
                return (
                  <button
                    key={drive}
                    onClick={() => toggleDrive(drive)}
                    className={`px-3 py-1.5 rounded-md text-xs font-semibold border flex items-center gap-1.5 transition-all active:scale-[0.97] cursor-pointer ${
                      active
                        ? "bg-[#3898db]/15 border-[#3898db]/45 text-[#4da8e8]"
                        : "bg-[#0c1015] border-[#202b38] text-[#5f7489] hover:text-[#e6edf5]"
                    }`}
                  >
                    <HardDrive className="w-3.5 h-3.5" />
                    {drive}
                  </button>
                );
              })}
            </div>
          </div>

          <button
            disabled={isScanning}
            onClick={() => runScan(includeThirdParty, selectedDrives)}
            className="px-6 py-2.5 rounded-md text-sm font-semibold steam-install-btn text-white flex items-center gap-2 active:scale-[0.98] cursor-pointer disabled:opacity-50"
          >
            <Radar className={`w-4 h-4 ${isScanning ? "animate-spin" : ""}`} />
            {isScanning ? "Diskler Taranıyor..." : "Taramayı Başlat"}
          </button>
        </div>

        <label className="flex items-center gap-2.5 text-xs text-[#b8cadc] cursor-pointer pt-1">
          <input
            type="checkbox"
            checked={includeThirdParty}
            onChange={(e) => setIncludeThirdParty(e.target.checked)}
            className="rounded accent-[#3898db]"
          />
          <span>
            Tüm disklerde harici / 3. parti (DRM-free, repack vb.) oyunları akıllı parmak izi
            motoruyla tara
          </span>
        </label>

        {lastScanSummary && (
          <div className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-5 gap-2.5 pt-3 border-t border-[#202b38]">
            <div className="bg-[#0c1015] border border-[#202b38] rounded-md p-3">
              <div className="text-[11px] text-[#5f7489]">Steam</div>
              <div className="text-lg font-bold text-[#4da8e8]">{lastScanSummary.steamFound}</div>
            </div>
            <div className="bg-[#0c1015] border border-[#202b38] rounded-md p-3">
              <div className="text-[11px] text-[#5f7489]">Epic Games</div>
              <div className="text-lg font-bold text-[#e6edf5]">{lastScanSummary.epicFound}</div>
            </div>
            <div className="bg-[#0c1015] border border-[#202b38] rounded-md p-3">
              <div className="text-[11px] text-[#5f7489]">GOG</div>
              <div className="text-lg font-bold text-[#d8a6ff]">{lastScanSummary.gogFound}</div>
            </div>
            <div className="bg-[#0c1015] border border-[#202b38] rounded-md p-3">
              <div className="text-[11px] text-[#5f7489]">Xbox / Store</div>
              <div className="text-lg font-bold text-[#6ee787]">{lastScanSummary.xboxFound}</div>
            </div>
            <div className="bg-[#0c1015] border border-[#202b38] rounded-md p-3">
              <div className="text-[11px] text-[#5f7489]">Riot Games</div>
              <div className="text-lg font-bold text-[#fda4af]">{lastScanSummary.riotFound}</div>
            </div>
            <div className="bg-[#0c1015] border border-[#202b38] rounded-md p-3">
              <div className="text-[11px] text-[#5f7489]">Ubisoft</div>
              <div className="text-lg font-bold text-[#8ab4ff]">{lastScanSummary.ubisoftFound ?? 0}</div>
            </div>
            <div className="bg-[#0c1015] border border-[#202b38] rounded-md p-3">
              <div className="text-[11px] text-[#5f7489]">EA App</div>
              <div className="text-lg font-bold text-[#ff9c7a]">{lastScanSummary.eaFound ?? 0}</div>
            </div>
            <div className="bg-[#0c1015] border border-[#202b38] rounded-md p-3">
              <div className="text-[11px] text-[#5f7489]">Battle.net</div>
              <div className="text-lg font-bold text-[#5ec8ff]">{lastScanSummary.battlenetFound ?? 0}</div>
            </div>
            <div className="bg-[#0c1015] border border-[#202b38] rounded-md p-3">
              <div className="text-[11px] text-[#5f7489]">Battlestate</div>
              <div className="text-lg font-bold text-[#e0b86c]">{lastScanSummary.bsgFound ?? 0}</div>
            </div>
            <div className="bg-[#0c1015] border border-[#202b38] rounded-md p-3">
              <div className="text-[11px] text-[#5f7489]">3. Parti Aday</div>
              <div className="text-lg font-bold text-[#5eead4]">
                {lastScanSummary.thirdPartyCandidates}
              </div>
            </div>
          </div>
        )}
      </div>

      {/* 3rd-Party Candidates Approval Queue */}
      <div className="space-y-3">
        <div className="flex items-center justify-between">
          <h2 className="text-sm font-bold text-[#e6edf5] flex items-center gap-2">
            <ShieldCheck className="w-4 h-4 text-[#5eead4]" />
            Onay Bekleyen 3. Parti Oyun Adayları ({candidates.length})
          </h2>
        </div>

        {candidates.length === 0 ? (
          <div className="bg-[#172029] border border-[#232f3d] rounded-lg p-8 text-center text-xs text-[#8ea3b8]">
            Şu an onay bekleyen 3. parti oyun adayı yok. Yukarıdan{" "}
            <strong className="text-[#e6edf5]">Taramayı Başlat</strong> butonuna tıklayarak tüm
            disklerindeki harici oyunları bulabilirsin.
          </div>
        ) : (
          <div className="space-y-2.5">
            {candidates.map((cand) => {
              const titleVal = editedTitles[cand.id] ?? cand.detectedTitle;
              return (
                <div
                  key={cand.id}
                  className="bg-[#172029] border border-[#232f3d] hover:border-[#2e3e52] rounded-lg p-4 flex flex-col md:flex-row md:items-center justify-between gap-4 transition-colors"
                >
                  <div className="min-w-0 flex-1 space-y-1.5">
                    <div className="flex flex-wrap items-center gap-2">
                      <input
                        value={titleVal}
                        onChange={(e) =>
                          setEditedTitles((prev) => ({ ...prev, [cand.id]: e.target.value }))
                        }
                        className="bg-[#0c1015] border border-[#202b38] rounded-md px-2.5 py-1 text-sm font-semibold text-[#e6edf5] focus:outline-none focus:border-[#3898db]"
                      />
                      <span className="px-2 py-0.5 rounded text-[11px] font-medium bg-[#3898db]/15 text-[#4da8e8] border border-[#3898db]/30 inline-flex items-center gap-1">
                        <Cpu className="w-3 h-3" />
                        {cand.engineHint}
                      </span>
                      <span className="px-2 py-0.5 rounded text-[11px] font-semibold bg-[#5ba32b]/20 text-[#9de66a] border border-[#5ba32b]/35">
                        Güven: %{cand.confidenceScore}
                      </span>
                      <span className="text-xs text-[#8ea3b8]">
                        {formatBytes(cand.diskSizeBytes)}
                      </span>
                    </div>

                    <div className="text-[11px] text-[#5f7489] font-mono truncate">
                      {cand.executablePath}
                    </div>

                    {cand.signals.length > 0 && (
                      <div className="flex flex-wrap gap-1 pt-0.5">
                        {cand.signals.map((sig) => (
                          <span
                            key={sig}
                            className="px-1.5 py-0.5 rounded bg-[#0c1015] border border-[#202b38] text-[10px] text-[#8ea3b8]"
                          >
                            {sig}
                          </span>
                        ))}
                      </div>
                    )}
                  </div>

                  <div className="flex items-center gap-2 shrink-0">
                    <button
                      onClick={() => approveCandidate(cand.id, titleVal)}
                      className="px-3.5 py-2 rounded-md text-xs font-semibold steam-play-btn text-white flex items-center gap-1.5 active:scale-[0.98] cursor-pointer"
                    >
                      <Check className="w-3.5 h-3.5" />
                      Kütüphaneye Ekle
                    </button>
                    <button
                      data-sound="remove"
                      onClick={() => ignoreCandidate(cand.id)}
                      className="px-3 py-2 rounded-md text-xs font-medium bg-[#131920] hover:bg-rose-950/60 border border-[#232f3d] hover:border-rose-500/40 text-[#8ea3b8] hover:text-rose-300 flex items-center gap-1 transition-all active:scale-[0.98] cursor-pointer"
                    >
                      <X className="w-3.5 h-3.5" />
                      Yoksay
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
