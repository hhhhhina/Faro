import { useEffect, useState, type ChangeEvent } from "react";
import {
  AlertTriangle,
  CalendarDays,
  CheckCircle2,
  Database,
  Download,
  FileSpreadsheet,
  Upload,
  X,
} from "lucide-react";
import {
  api,
  type BackupRestoreSummary,
  type ImportPreview,
  type ImportResult,
} from "../lib/api";
import { useAppStore } from "../stores/appStore";
import { useThemeStore } from "../stores/themeStore";

function readFileAsText(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      if (typeof reader.result === "string") {
        resolve(reader.result);
      } else {
        reject(new Error("无法读取文件内容"));
      }
    };
    reader.onerror = () => reject(reader.error ?? new Error("读取文件失败"));
    reader.readAsText(file, "utf-8");
  });
}

function downloadJsonFile(filename: string, raw: string): void {
  if (typeof URL === "undefined" || typeof URL.createObjectURL !== "function") {
    return;
  }
  const blob = new Blob([raw], { type: "application/json;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  if (typeof URL.revokeObjectURL === "function") {
    window.setTimeout(() => {
      if (typeof URL.revokeObjectURL === "function") {
        URL.revokeObjectURL(url);
      }
    }, 1000);
  }
}

function errorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

function PreviewCard({
  testId,
  preview,
}: {
  testId: string;
  preview: ImportPreview;
}) {
  return (
    <div
      data-testid={testId}
      className="space-y-2 rounded-xl border p-3 text-xs"
      style={{
        borderColor: "var(--accent)",
        backgroundColor: "var(--accent-soft)",
      }}
    >
      <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
        <div>
          <p className="text-[0.6875rem]" style={{ color: "var(--text-secondary)" }}>
            清单数
          </p>
          <p className="font-semibold tabular-nums" style={{ color: "var(--text-primary)" }}>
            {preview.list_names.length}
          </p>
        </div>
        <div>
          <p className="text-[0.6875rem]" style={{ color: "var(--text-secondary)" }}>
            任务数
          </p>
          <p className="font-semibold tabular-nums" style={{ color: "var(--text-primary)" }}>
            {preview.total_items}
          </p>
        </div>
        <div>
          <p className="text-[0.6875rem]" style={{ color: "var(--text-secondary)" }}>
            子任务数
          </p>
          <p className="font-semibold tabular-nums" style={{ color: "var(--text-primary)" }}>
            {preview.subtask_count}
          </p>
        </div>
        <div>
          <p className="text-[0.6875rem]" style={{ color: "var(--text-secondary)" }}>
            潜在重复
          </p>
          <p className="font-semibold tabular-nums" style={{ color: "var(--text-primary)" }}>
            {preview.duplicate_count}
          </p>
        </div>
      </div>

      {preview.sample_titles.length > 0 && (
        <p className="truncate text-[0.6875rem]" style={{ color: "var(--text-secondary)" }}>
          示例：{preview.sample_titles.slice(0, 3).join(" · ")}
        </p>
      )}

      {preview.warnings.length > 0 && (
        <ul
          className="space-y-0.5 rounded-lg border px-2.5 py-1.5 text-[0.6875rem]"
          style={{
            borderColor: "rgba(217, 119, 6, 0.35)",
            backgroundColor: "rgba(217, 119, 6, 0.1)",
            color: "#d97706",
          }}
        >
          {preview.warnings.map((w, idx) => (
            <li key={`${idx}-${w}`}>警告：{w}</li>
          ))}
        </ul>
      )}
    </div>
  );
}

export function SettingsBackupTab() {
  const lists = useAppStore((s) => s.lists);

  // TickTick CSV state
  const [csvText, setCsvText] = useState("");
  const [csvFileName, setCsvFileName] = useState<string | null>(null);
  const [csvPreview, setCsvPreview] = useState<ImportPreview | null>(null);
  const [csvSkipDuplicates, setCsvSkipDuplicates] = useState(true);
  const [csvResult, setCsvResult] = useState<ImportResult | null>(null);

  // ICS state
  const [icsText, setIcsText] = useState("");
  const [icsFileName, setIcsFileName] = useState<string | null>(null);
  const [icsTargetListId, setIcsTargetListId] = useState("");
  const [icsPreview, setIcsPreview] = useState<ImportPreview | null>(null);
  const [icsSkipDuplicates, setIcsSkipDuplicates] = useState(true);
  const [icsResult, setIcsResult] = useState<ImportResult | null>(null);

  // Backup state
  const [backupText, setBackupText] = useState("");
  const [backupFileName, setBackupFileName] = useState<string | null>(null);
  const [backupStatus, setBackupStatus] = useState<string | null>(null);
  const [backupSummary, setBackupSummary] = useState<BackupRestoreSummary | null>(null);
  const [confirmReplace, setConfirmReplace] = useState(false);

  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (icsTargetListId && !lists.some((list) => list.id === icsTargetListId)) {
      setIcsTargetListId("");
    }
  }, [lists, icsTargetListId]);

  async function refreshAppData(includeAppearance = false) {
    useAppStore.getState().bumpDataVersion();
    const jobs: Array<Promise<unknown>> = [useAppStore.getState().refreshAll()];
    if (includeAppearance) {
      jobs.push(useThemeStore.getState().loadAppearance());
    }
    await Promise.all(jobs);
  }

  async function runCsvPreview(raw: string) {
    const trimmed = raw.trim();
    if (!trimmed) {
      setError("请先选择 CSV 文件或粘贴内容");
      return;
    }
    setBusyKey("csv-preview");
    setError(null);
    setCsvResult(null);
    try {
      const preview = await api.importTicktickCsvPreview(raw);
      setCsvPreview(preview);
    } catch (err) {
      setCsvPreview(null);
      setError(errorMessage(err));
    } finally {
      setBusyKey(null);
    }
  }

  async function handleCsvFilePick(e: ChangeEvent<HTMLInputElement>) {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    try {
      const content = await readFileAsText(file);
      setCsvFileName(file.name);
      setCsvText(content);
      await runCsvPreview(content);
    } catch (err) {
      setError(errorMessage(err));
    }
  }

  async function handleCsvImport() {
    if (!csvText.trim()) return;
    setBusyKey("csv-import");
    setError(null);
    try {
      const res = await api.importTicktickCsv(csvText, csvSkipDuplicates);
      setCsvResult(res);
      setCsvPreview(null);
      await refreshAppData(false);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusyKey(null);
    }
  }

  async function runIcsPreview(raw: string, targetListId: string) {
    if (!raw.trim()) {
      setError("请先选择 .ics 文件或粘贴内容");
      return;
    }
    setBusyKey("ics-preview");
    setError(null);
    setIcsResult(null);
    try {
      const preview = await api.importIcsPreview(raw, targetListId || null);
      setIcsPreview(preview);
    } catch (err) {
      setIcsPreview(null);
      setError(errorMessage(err));
    } finally {
      setBusyKey(null);
    }
  }

  async function handleIcsFilePick(e: ChangeEvent<HTMLInputElement>) {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    try {
      const content = await readFileAsText(file);
      setIcsFileName(file.name);
      setIcsText(content);
      await runIcsPreview(content, icsTargetListId);
    } catch (err) {
      setError(errorMessage(err));
    }
  }

  async function handleIcsImport() {
    if (!icsText.trim()) return;
    setBusyKey("ics-import");
    setError(null);
    try {
      const res = await api.importIcs(icsText, icsTargetListId || null, icsSkipDuplicates);
      setIcsResult(res);
      setIcsPreview(null);
      await refreshAppData(false);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusyKey(null);
    }
  }

  async function handleExportBackup() {
    setBusyKey("backup-export");
    setError(null);
    setBackupStatus(null);
    try {
      const raw = await api.backupExportJson();
      const dateStamp = new Date().toISOString().slice(0, 10);
      downloadJsonFile(`faro-backup-${dateStamp}.json`, raw);
      setBackupStatus(`已导出完整备份（faro-backup-${dateStamp}.json）`);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusyKey(null);
    }
  }

  async function handleBackupFilePick(e: ChangeEvent<HTMLInputElement>) {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    setError(null);
    setConfirmReplace(false);
    setBackupSummary(null);
    try {
      const content = await readFileAsText(file);
      setBackupFileName(file.name);
      setBackupText(content);
      setBackupStatus(`已载入备份文件：${file.name}`);
    } catch (err) {
      setError(errorMessage(err));
    }
  }

  async function handleRestoreBackup(mode: "merge" | "replace") {
    if (!backupText.trim()) {
      setError("请先选择有效的 JSON 备份文件");
      return;
    }
    setBusyKey(`backup-${mode}`);
    setError(null);
    setConfirmReplace(false);
    try {
      const summary = await api.backupImportJson(backupText, mode);
      setBackupSummary(summary);
      setBackupStatus(mode === "replace" ? "已完成覆盖恢复" : "已完成合并导入");
      await refreshAppData(true);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusyKey(null);
    }
  }

  return (
    <div data-testid="settings-backup-tab" className="space-y-6">
      {error && (
        <div
          role="alert"
          className="flex items-center justify-between gap-2 rounded-xl border px-3 py-2 text-xs"
          style={{
            borderColor: "rgba(239, 68, 68, 0.35)",
            backgroundColor: "rgba(239, 68, 68, 0.12)",
            color: "#ef4444",
          }}
        >
          <span>{error}</span>
          <button
            type="button"
            aria-label="关闭导入备份错误提示"
            onClick={() => setError(null)}
            className="rounded p-0.5 hover:bg-black/10"
          >
            <X size={13} />
          </button>
        </div>
      )}

      {/* 1. TickTick CSV Import */}
      <section data-testid="csv-import-section" className="space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3
              className="flex items-center gap-1.5 text-xs font-semibold"
              style={{ color: "var(--text-primary)" }}
            >
              <FileSpreadsheet size={14} style={{ color: "var(--accent)" }} />
              滴答清单 CSV 导入
            </h3>
            <p className="mt-0.5 text-[0.6875rem]" style={{ color: "var(--text-tertiary)" }}>
              先预览清单数、任务数、子任务与重复项，再确认写入
            </p>
          </div>
          <div className="flex items-center gap-2">
            <label
              className="dida-transition cursor-pointer border px-2.5 py-1 text-xs font-medium"
              style={{
                borderRadius: "var(--radius-control)",
                borderColor: "var(--border-subtle)",
                backgroundColor: "var(--bg-elevated)",
                color: "var(--text-primary)",
              }}
            >
              选择 CSV 文件
              <input
                type="file"
                aria-label="选择滴答清单 CSV 文件"
                accept=".csv,text/csv"
                onChange={(e) => void handleCsvFilePick(e)}
                className="hidden"
              />
            </label>
            <button
              type="button"
              disabled={busyKey === "csv-preview" || !csvText.trim()}
              onClick={() => void runCsvPreview(csvText)}
              className="dida-transition border px-2.5 py-1 text-xs font-medium disabled:opacity-50"
              style={{
                borderRadius: "var(--radius-control)",
                borderColor: "var(--border-subtle)",
                backgroundColor: "var(--bg-hover)",
                color: "var(--text-secondary)",
              }}
            >
              预览 CSV
            </button>
          </div>
        </div>

        {csvFileName && (
          <p className="text-[0.6875rem]" style={{ color: "var(--text-secondary)" }}>
            已选择：{csvFileName}
          </p>
        )}

        <textarea
          aria-label="滴答清单 CSV 内容"
          rows={3}
          value={csvText}
          onChange={(e) => {
            setCsvText(e.target.value);
            setCsvPreview(null);
            setCsvResult(null);
          }}
          placeholder="也可在此直接粘贴滴答清单导出的 CSV 内容..."
          className="control-surface w-full resize-y px-3 py-2 font-mono text-xs"
        />

        {csvPreview && (
          <div className="space-y-2.5">
            <PreviewCard testId="csv-import-preview" preview={csvPreview} />
            <div className="flex flex-wrap items-center justify-between gap-2">
              <label
                className="inline-flex cursor-pointer items-center gap-1.5 text-xs"
                style={{ color: "var(--text-secondary)" }}
              >
                <input
                  type="checkbox"
                  checked={csvSkipDuplicates}
                  onChange={(e) => setCsvSkipDuplicates(e.target.checked)}
                  className="accent-[var(--accent)]"
                />
                跳过重复项
              </label>
              <button
                type="button"
                disabled={busyKey === "csv-import"}
                onClick={() => void handleCsvImport()}
                className="dida-transition inline-flex items-center gap-1 px-3 py-1.5 text-xs font-medium text-white disabled:opacity-50"
                style={{
                  borderRadius: "var(--radius-control)",
                  backgroundColor: "var(--accent)",
                }}
              >
                <Upload size={12} />
                确认导入
              </button>
            </div>
          </div>
        )}

        {csvResult && (
          <div
            className="flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs"
            style={{
              backgroundColor: "var(--accent-soft)",
              color: "var(--accent)",
            }}
          >
            <CheckCircle2 size={13} />
            <span>
              导入完成：清单 {csvResult.imported_lists} 个 · 任务 {csvResult.imported_tasks} 条 · 子任务{" "}
              {csvResult.imported_subtasks} 条 · 跳过重复 {csvResult.skipped_duplicates} 条
            </span>
          </div>
        )}
      </section>

      {/* 2. Standard .ics Calendar Import */}
      <section
        data-testid="ics-import-section"
        className="space-y-3 pt-4"
        style={{ borderTop: "1px solid var(--border-subtle)" }}
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3
              className="flex items-center gap-1.5 text-xs font-semibold"
              style={{ color: "var(--text-primary)" }}
            >
              <CalendarDays size={14} style={{ color: "var(--accent)" }} />
              标准 .ics 日历导入
            </h3>
            <p className="mt-0.5 text-[0.6875rem]" style={{ color: "var(--text-tertiary)" }}>
              导入 VEVENT / VTODO 至收集箱或指定清单
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <select
              aria-label="目标清单"
              value={icsTargetListId}
              onChange={(e) => {
                const nextId = e.target.value;
                setIcsTargetListId(nextId);
                if (icsPreview && icsText.trim()) {
                  void runIcsPreview(icsText, nextId);
                }
              }}
              className="control-surface px-2.5 py-1 text-xs"
            >
              <option value="">收集箱</option>
              {lists.map((list) => (
                <option key={list.id} value={list.id}>
                  {list.name}
                </option>
              ))}
            </select>
            <label
              className="dida-transition cursor-pointer border px-2.5 py-1 text-xs font-medium"
              style={{
                borderRadius: "var(--radius-control)",
                borderColor: "var(--border-subtle)",
                backgroundColor: "var(--bg-elevated)",
                color: "var(--text-primary)",
              }}
            >
              选择 .ics 文件
              <input
                type="file"
                aria-label="选择 .ics 日历文件"
                accept=".ics,text/calendar"
                onChange={(e) => void handleIcsFilePick(e)}
                className="hidden"
              />
            </label>
            <button
              type="button"
              disabled={busyKey === "ics-preview" || !icsText.trim()}
              onClick={() => void runIcsPreview(icsText, icsTargetListId)}
              className="dida-transition border px-2.5 py-1 text-xs font-medium disabled:opacity-50"
              style={{
                borderRadius: "var(--radius-control)",
                borderColor: "var(--border-subtle)",
                backgroundColor: "var(--bg-hover)",
                color: "var(--text-secondary)",
              }}
            >
              预览 ICS
            </button>
          </div>
        </div>

        {icsFileName && (
          <p className="text-[0.6875rem]" style={{ color: "var(--text-secondary)" }}>
            已选择：{icsFileName}
          </p>
        )}

        <textarea
          aria-label="ICS 日历内容"
          rows={3}
          value={icsText}
          onChange={(e) => {
            setIcsText(e.target.value);
            setIcsPreview(null);
            setIcsResult(null);
          }}
          placeholder="也可在此直接粘贴 iCalendar (.ics) 内容..."
          className="control-surface w-full resize-y px-3 py-2 font-mono text-xs"
        />

        {icsPreview && (
          <div className="space-y-2.5">
            <PreviewCard testId="ics-import-preview" preview={icsPreview} />
            <div className="flex flex-wrap items-center justify-between gap-2">
              <label
                className="inline-flex cursor-pointer items-center gap-1.5 text-xs"
                style={{ color: "var(--text-secondary)" }}
              >
                <input
                  type="checkbox"
                  checked={icsSkipDuplicates}
                  onChange={(e) => setIcsSkipDuplicates(e.target.checked)}
                  className="accent-[var(--accent)]"
                />
                跳过重复项
              </label>
              <button
                type="button"
                disabled={busyKey === "ics-import"}
                onClick={() => void handleIcsImport()}
                className="dida-transition inline-flex items-center gap-1 px-3 py-1.5 text-xs font-medium text-white disabled:opacity-50"
                style={{
                  borderRadius: "var(--radius-control)",
                  backgroundColor: "var(--accent)",
                }}
              >
                <Upload size={12} />
                确认导入
              </button>
            </div>
          </div>
        )}

        {icsResult && (
          <div
            className="flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs"
            style={{
              backgroundColor: "var(--accent-soft)",
              color: "var(--accent)",
            }}
          >
            <CheckCircle2 size={13} />
            <span>
              导入完成：任务 {icsResult.imported_tasks} 条 · 跳过重复{" "}
              {icsResult.skipped_duplicates} 条
            </span>
          </div>
        )}
      </section>

      {/* 3. Full Lossless JSON Backup & Restore */}
      <section
        data-testid="json-backup-section"
        className="space-y-3 pt-4"
        style={{ borderTop: "1px solid var(--border-subtle)" }}
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3
              className="flex items-center gap-1.5 text-xs font-semibold"
              style={{ color: "var(--text-primary)" }}
            >
              <Database size={14} style={{ color: "var(--accent)" }} />
              全量无损 JSON 备份与恢复
            </h3>
            <p className="mt-0.5 text-[0.6875rem]" style={{ color: "var(--text-tertiary)" }}>
              涵盖清单、任务、标签、习惯记录、专注记录与外观主题配置
            </p>
          </div>

          <button
            type="button"
            disabled={busyKey === "backup-export"}
            onClick={() => void handleExportBackup()}
            className="dida-transition inline-flex items-center gap-1 border px-3 py-1.5 text-xs font-medium disabled:opacity-50"
            style={{
              borderRadius: "var(--radius-control)",
              borderColor: "var(--border-subtle)",
              backgroundColor: "var(--bg-elevated)",
              color: "var(--text-primary)",
            }}
          >
            <Download size={12} />
            导出完整备份 (.json)
          </button>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <label
            className="dida-transition cursor-pointer border px-2.5 py-1.5 text-xs font-medium"
            style={{
              borderRadius: "var(--radius-control)",
              borderColor: "var(--border-subtle)",
              backgroundColor: "var(--bg-elevated)",
              color: "var(--text-primary)",
            }}
          >
            选择备份文件
            <input
              type="file"
              aria-label="选择备份 JSON 文件"
              accept=".json,application/json"
              onChange={(e) => void handleBackupFilePick(e)}
              className="hidden"
            />
          </label>

          <button
            type="button"
            disabled={!backupText.trim() || busyKey === "backup-merge" || busyKey === "backup-replace"}
            onClick={() => void handleRestoreBackup("merge")}
            className="dida-transition inline-flex items-center gap-1 px-3 py-1.5 text-xs font-medium text-white disabled:opacity-50"
            style={{
              borderRadius: "var(--radius-control)",
              backgroundColor: "var(--accent)",
            }}
          >
            <Upload size={12} />
            合并导入
          </button>

          <button
            type="button"
            disabled={!backupText.trim() || busyKey === "backup-merge" || busyKey === "backup-replace"}
            onClick={() => setConfirmReplace(true)}
            className="dida-transition border px-3 py-1.5 text-xs font-medium disabled:opacity-50"
            style={{
              borderRadius: "var(--radius-control)",
              borderColor: "rgba(239, 68, 68, 0.35)",
              backgroundColor: "rgba(239, 68, 68, 0.08)",
              color: "#ef4444",
            }}
          >
            覆盖恢复
          </button>

          {backupFileName && (
            <span className="text-[0.6875rem]" style={{ color: "var(--text-secondary)" }}>
              {backupFileName}
            </span>
          )}
        </div>

        {confirmReplace && (
          <div
            role="alertdialog"
            aria-label="确认覆盖恢复"
            className="flex flex-wrap items-center justify-between gap-2 rounded-xl border px-3 py-2.5 text-xs"
            style={{
              borderColor: "rgba(239, 68, 68, 0.4)",
              backgroundColor: "rgba(239, 68, 68, 0.1)",
              color: "#ef4444",
            }}
          >
            <span className="inline-flex items-center gap-1.5">
              <AlertTriangle size={14} />
              覆盖恢复将替换现有数据，确认继续？
            </span>
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() => setConfirmReplace(false)}
                className="dida-transition rounded-lg border px-2.5 py-1 text-xs font-medium"
                style={{
                  borderColor: "var(--border-subtle)",
                  backgroundColor: "var(--bg-elevated)",
                  color: "var(--text-secondary)",
                }}
              >
                取消
              </button>
              <button
                type="button"
                disabled={busyKey === "backup-replace"}
                onClick={() => void handleRestoreBackup("replace")}
                className="dida-transition rounded-lg px-2.5 py-1 text-xs font-medium text-white disabled:opacity-50"
                style={{ backgroundColor: "#ef4444" }}
              >
                确认覆盖恢复
              </button>
            </div>
          </div>
        )}

        {backupStatus && (
          <div
            className="flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs"
            style={{
              backgroundColor: "var(--accent-soft)",
              color: "var(--accent)",
            }}
          >
            <CheckCircle2 size={13} />
            <span>{backupStatus}</span>
          </div>
        )}

        {backupSummary && (
          <p className="text-[0.6875rem]" style={{ color: "var(--text-secondary)" }}>
            已恢复：文件夹 {backupSummary.folders} · 清单 {backupSummary.lists} · 任务{" "}
            {backupSummary.tasks} · 习惯 {backupSummary.habits} · 打卡记录 {backupSummary.habit_logs} ·
            专注记录 {backupSummary.focus_sessions} · 主题{" "}
            {backupSummary.theme_restored ? "已同步" : "保持原样"}
          </p>
        )}
      </section>
    </div>
  );
}
