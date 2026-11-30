import { open } from "@tauri-apps/plugin-dialog";
import { FolderOpen, Save, X } from "lucide-react";
import { useState } from "react";
import { useLauncherStore } from "../stores/useLauncherStore";
import type { GameRecord } from "../types/game";

interface Props {
  game: GameRecord;
  onClose: () => void;
}

export function EditGameModal({ game, onClose }: Props) {
  const { updateGame } = useLauncherStore();

  const [title, setTitle] = useState(game.title);
  const [executablePath, setExecutablePath] = useState(game.executablePath ?? "");
  const [installPath, setInstallPath] = useState(game.installPath ?? "");
  const [coverUrl, setCoverUrl] = useState(game.metadata.coverUrl ?? "");
  const [heroUrl, setHeroUrl] = useState(game.metadata.heroUrl ?? "");
  const [metacritic, setMetacritic] = useState(
    game.metadata.metacriticScore != null ? String(game.metadata.metacriticScore) : ""
  );
  const [hltbMain, setHltbMain] = useState(
    game.metadata.hltbMainHours != null ? String(game.metadata.hltbMainHours) : ""
  );
  const [hltbExtra, setHltbExtra] = useState(
    game.metadata.hltbExtraHours != null ? String(game.metadata.hltbExtraHours) : ""
  );
  const [hltb100, setHltb100] = useState(
    game.metadata.hltbCompletionistHours != null
      ? String(game.metadata.hltbCompletionistHours)
      : ""
  );
  const [summary, setSummary] = useState(game.metadata.summary ?? "");

  async function pickExe() {
    const selected = await open({
      multiple: false,
      filters: [{ name: "Çalıştırılabilir", extensions: ["exe", "bat", "lnk"] }],
    });
    if (typeof selected === "string") {
      setExecutablePath(selected);
    }
  }

  async function handleSave(e: React.FormEvent) {
    e.preventDefault();
    await updateGame({
      id: game.id,
      title: title.trim() || game.title,
      executablePath: executablePath.trim() || undefined,
      installPath: installPath.trim() || undefined,
      coverUrl: coverUrl.trim() || undefined,
      heroUrl: heroUrl.trim() || undefined,
      metacriticScore: metacritic.trim() ? Number(metacritic) : undefined,
      hltbMainHours: hltbMain.trim() ? Number(hltbMain) : undefined,
      hltbExtraHours: hltbExtra.trim() ? Number(hltbExtra) : undefined,
      hltbCompletionistHours: hltb100.trim() ? Number(hltb100) : undefined,
      summary: summary.trim() || undefined,
    });
    onClose();
  }

  return (
    <div className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4">
      <div className="bg-[#172029] border border-[#232f3d] rounded-lg w-full max-w-2xl max-h-[90vh] flex flex-col shadow-2xl overflow-hidden animate-modal-in">
        <div className="px-5 py-4 bg-[#121820] border-b border-[#1e2733] flex items-center justify-between">
          <h3 className="font-bold text-[#e6edf5] text-sm">Oyunu Düzenle</h3>
          <button
            onClick={onClose}
            aria-label="Pencereyi kapat"
            className="text-[#8ea3b8] hover:text-[#e6edf5] cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <form onSubmit={handleSave} className="p-5 space-y-4 overflow-y-auto text-sm">
          <div>
            <label className="block text-xs text-[#8ea3b8] mb-1">Oyun Adı</label>
            <input
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              className="w-full bg-[#0c1015] border border-[#202b38] rounded-md px-3 py-2 text-xs text-[#e6edf5] focus:outline-none focus:border-[#3898db]"
            />
          </div>

          <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
            <div>
              <label className="block text-xs text-[#8ea3b8] mb-1">Çalıştırılabilir (.exe)</label>
              <div className="flex gap-1.5">
                <input
                  value={executablePath}
                  onChange={(e) => setExecutablePath(e.target.value)}
                  className="flex-1 bg-[#0c1015] border border-[#202b38] rounded-md px-3 py-2 text-xs text-[#e6edf5] focus:outline-none focus:border-[#3898db]"
                />
                <button
                  type="button"
                  onClick={pickExe}
                  className="px-2.5 bg-[#131920] hover:bg-[#1e2a36] border border-[#232f3d] rounded-md text-[#8ea3b8] hover:text-[#e6edf5] cursor-pointer"
                >
                  <FolderOpen className="w-4 h-4" />
                </button>
              </div>
            </div>

            <div>
              <label className="block text-xs text-[#8ea3b8] mb-1">Kurulum Klasörü</label>
              <input
                value={installPath}
                onChange={(e) => setInstallPath(e.target.value)}
                className="w-full bg-[#0c1015] border border-[#202b38] rounded-md px-3 py-2 text-xs text-[#e6edf5] focus:outline-none focus:border-[#3898db]"
              />
            </div>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
            <div>
              <label className="block text-xs text-[#8ea3b8] mb-1">Cover Art URL (2:3)</label>
              <input
                value={coverUrl}
                onChange={(e) => setCoverUrl(e.target.value)}
                placeholder="https://..."
                className="w-full bg-[#0c1015] border border-[#202b38] rounded-md px-3 py-2 text-xs text-[#e6edf5] placeholder-[#5f7489] focus:outline-none focus:border-[#3898db]"
              />
            </div>
            <div>
              <label className="block text-xs text-[#8ea3b8] mb-1">Splash Art / Hero URL</label>
              <input
                value={heroUrl}
                onChange={(e) => setHeroUrl(e.target.value)}
                placeholder="https://..."
                className="w-full bg-[#0c1015] border border-[#202b38] rounded-md px-3 py-2 text-xs text-[#e6edf5] placeholder-[#5f7489] focus:outline-none focus:border-[#3898db]"
              />
            </div>
          </div>

          <div className="grid grid-cols-2 md:grid-cols-4 gap-3">
            <div>
              <label className="block text-xs text-[#8ea3b8] mb-1">Metacritic (0-100)</label>
              <input
                type="number"
                min={0}
                max={100}
                value={metacritic}
                onChange={(e) => setMetacritic(e.target.value)}
                className="w-full bg-[#0c1015] border border-[#202b38] rounded-md px-3 py-2 text-xs text-[#e6edf5] focus:outline-none focus:border-[#3898db]"
              />
            </div>
            <div>
              <label className="block text-xs text-[#8ea3b8] mb-1">HLTB Ana (saat)</label>
              <input
                type="number"
                step="0.5"
                value={hltbMain}
                onChange={(e) => setHltbMain(e.target.value)}
                className="w-full bg-[#0c1015] border border-[#202b38] rounded-md px-3 py-2 text-xs text-[#e6edf5] focus:outline-none focus:border-[#3898db]"
              />
            </div>
            <div>
              <label className="block text-xs text-[#8ea3b8] mb-1">HLTB Ekstra (saat)</label>
              <input
                type="number"
                step="0.5"
                value={hltbExtra}
                onChange={(e) => setHltbExtra(e.target.value)}
                className="w-full bg-[#0c1015] border border-[#202b38] rounded-md px-3 py-2 text-xs text-[#e6edf5] focus:outline-none focus:border-[#3898db]"
              />
            </div>
            <div>
              <label className="block text-xs text-[#8ea3b8] mb-1">HLTB %100 (saat)</label>
              <input
                type="number"
                step="0.5"
                value={hltb100}
                onChange={(e) => setHltb100(e.target.value)}
                className="w-full bg-[#0c1015] border border-[#202b38] rounded-md px-3 py-2 text-xs text-[#e6edf5] focus:outline-none focus:border-[#3898db]"
              />
            </div>
          </div>

          <div>
            <label className="block text-xs text-[#8ea3b8] mb-1">Açıklama</label>
            <textarea
              rows={3}
              value={summary}
              onChange={(e) => setSummary(e.target.value)}
              className="w-full bg-[#0c1015] border border-[#202b38] rounded-md px-3 py-2 text-xs text-[#e6edf5] focus:outline-none focus:border-[#3898db]"
            />
          </div>

          <div className="flex justify-end gap-2 pt-2">
            <button
              type="button"
              data-sound="remove"
              onClick={onClose}
              className="px-4 py-2 rounded-md text-xs font-medium bg-[#131920] hover:bg-[#1e2a36] border border-[#232f3d] text-[#8ea3b8] hover:text-[#e6edf5] active:scale-[0.98] cursor-pointer"
            >
              İptal
            </button>
            <button
              type="submit"
              className="px-4 py-2 rounded-md text-xs font-semibold steam-install-btn text-white flex items-center gap-1.5 active:scale-[0.98] cursor-pointer"
            >
              <Save className="w-3.5 h-3.5" />
              Kaydet
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
