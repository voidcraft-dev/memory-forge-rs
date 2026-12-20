import { invoke } from "@tauri-apps/api/core";
import type {
  BatchEraseResult,
  CodexMetadata,
  DashboardSummary,
  DesktopSettingsPatch,
  DesktopSnapshot,
  EditorTarget,
  EditLogEntry,
  EraseTarget,
  PromptCreateInput,
  PromptItem,
  PromptUpdateInput,
  RawJsonlExportResult,
  RawJsonlImportPreview,
  RawJsonlImportResult,
  Session,
  SessionDetail,
  SessionListResult,
  UpdateInfo,
} from "@/features/desktop/types";

const STORAGE_KEY = "memory-forge.snapshot";

const defaultSettings = {
  theme: "chrono" as const,
  locale: "zh-CN" as const,
  closeToTrayOnClose: true,
  launchOnStartup: false,
  reduceMotion: false,
  hideEmptySessions: true,
  claudeHome: null,
  codexHome: null,
  codexProjectRoot: null,
  cursorHome: null,
  opencodePath: null,
  kiroHome: null,
  kiroIdeHome: null,
  geminiHome: null,
  grokHome: null,
  piHome: null,
  zcodeHome: null,
  workbuddyHome: null,
  cindyHome: null,
  cindyGlobalHome: null,
  zedHome: null,
  dshHome: null,
  qoderCnHome: null,
  qwenHome: null,
  clineHome: null,
  antigravityHome: null,
  codebuddyHome: null,
  devinHome: null,
  preferredTerminal: null,
  visiblePlatforms: [
    "claude",
    "codex",
    "opencode",
    "grok",
    "pi",
    "cursor",
    "kiro",
    "kiro-ide",
    "gemini",
    "zcode",
    "workbuddy",
    "cindy",
    "cindy-global",
    "zed",
    "dsh",
    "qoder-cn",
    "qwen",
    "cline",
    "antigravity",
    "codebuddy",
    "devin",
  ] as string[],
  navigationItems: [
    "claude",
    "codex",
    "terminal-sessions",
    "opencode",
    "grok",
    "pi",
    "cursor",
    "kiro",
    "kiro-ide",
    "gemini",
    "zcode",
    "workbuddy",
    "cindy",
    "cindy-global",
    "zed",
    "dsh",
    "qoder-cn",
    "qwen",
    "cline",
    "antigravity",
    "codebuddy",
    "devin",
  ] as string[],
};

function isTauriRuntime() {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function defaultWebSnapshot(): DesktopSnapshot {
  return {
    appName: "Memory Forge",
    version: "3.0.0",
    runtime: "web-preview",
    configDir: "browser://local-storage",
    configFile: "browser://local-storage/settings.json",
    dataDir: "browser://cache",
    dbPath: "browser://cache/memory-forge.db",
    trayAvailable: false,
    autostartSupported: false,
    settings: defaultSettings,
  };
}

function readWebSnapshot() {
  if (typeof window === "undefined") return defaultWebSnapshot();
  const raw = window.localStorage.getItem(STORAGE_KEY);
  if (!raw) return defaultWebSnapshot();
  try {
    return JSON.parse(raw) as DesktopSnapshot;
  } catch {
    return defaultWebSnapshot();
  }
}

function writeWebSnapshot(snapshot: DesktopSnapshot) {
  if (typeof window === "undefined") return;
  window.localStorage.setItem(STORAGE_KEY, JSON.stringify(snapshot));
}

// ─── Desktop ───

export async function loadDesktopSnapshot(): Promise<DesktopSnapshot> {
  if (!isTauriRuntime()) {
    const snapshot = readWebSnapshot();
    writeWebSnapshot(snapshot);
    return snapshot;
  }
  return invoke<DesktopSnapshot>("app_bootstrap");
}

export async function updateDesktopSettings(
  patch: DesktopSettingsPatch
): Promise<DesktopSnapshot> {
  if (!isTauriRuntime()) {
    const current = readWebSnapshot();
    const next = { ...current, settings: { ...current.settings, ...patch } };
    writeWebSnapshot(next);
    return next;
  }
  return invoke<DesktopSnapshot>("app_settings_set", { patch });
}

// ─── Prompt API ───

// Web fallback storage for prompts
const PROMPTS_STORAGE_KEY = "memory-forge.prompts";

function readWebPrompts(): PromptItem[] {
  if (typeof window === "undefined") return [];
  const raw = window.localStorage.getItem(PROMPTS_STORAGE_KEY);
  if (!raw) return [];
  try {
    return JSON.parse(raw);
  } catch {
    return [];
  }
}

function writeWebPrompts(prompts: PromptItem[]) {
  if (typeof window === "undefined") return;
  window.localStorage.setItem(PROMPTS_STORAGE_KEY, JSON.stringify(prompts));
}

let webPromptId = Date.now();

export async function listPrompts(
  search?: string,
  tag?: string
): Promise<PromptItem[]> {
  if (!isTauriRuntime()) {
    let prompts = readWebPrompts();
    if (search) {
      const q = search.toLowerCase();
      prompts = prompts.filter(
        (p) =>
          p.name.toLowerCase().includes(q) ||
          p.content.toLowerCase().includes(q)
      );
    }
    if (tag) {
      prompts = prompts.filter((p) =>
        p.tags.split(",").some((t) => t.trim() === tag)
      );
    }
    return prompts;
  }
  return invoke<PromptItem[]>("prompt_list", { search: search ?? null, tag: tag ?? null });
}

export async function createPrompt(
  input: PromptCreateInput
): Promise<PromptItem> {
  if (!isTauriRuntime()) {
    const prompts = readWebPrompts();
    const now = new Date().toISOString();
    const newPrompt: PromptItem = {
      id: ++webPromptId,
      name: input.name,
      content: input.content,
      tags: input.tags.join(","),
      useCount: 0,
      createdAt: now,
      updatedAt: now,
    };
    prompts.unshift(newPrompt);
    writeWebPrompts(prompts);
    return newPrompt;
  }
  return invoke<PromptItem>("prompt_create", { input });
}

export async function updatePrompt(
  id: number,
  input: PromptUpdateInput
): Promise<PromptItem> {
  if (!isTauriRuntime()) {
    const prompts = readWebPrompts();
    const idx = prompts.findIndex((p) => p.id === id);
    if (idx === -1) throw new Error("Prompt not found");
    const updated = {
      ...prompts[idx],
      ...Object.fromEntries(
        Object.entries(input).filter(([_, v]) => v !== undefined)
      ),
      tags: input.tags ? input.tags.join(",") : prompts[idx].tags,
      updatedAt: new Date().toISOString(),
    } as PromptItem;
    prompts[idx] = updated;
    writeWebPrompts(prompts);
    return updated;
  }
  return invoke<PromptItem>("prompt_update", { id, input });
}

export async function deletePrompt(id: number): Promise<void> {
  if (!isTauriRuntime()) {
    const prompts = readWebPrompts().filter((p) => p.id !== id);
    writeWebPrompts(prompts);
    return;
  }
  return invoke("prompt_delete", { id });
}

export async function incrementPromptUse(
  id: number
): Promise<PromptItem> {
  if (!isTauriRuntime()) {
    const prompts = readWebPrompts();
    const idx = prompts.findIndex((p) => p.id === id);
    if (idx === -1) throw new Error("Prompt not found");
    prompts[idx].useCount++;
    prompts[idx].updatedAt = new Date().toISOString();
    writeWebPrompts(prompts);
    return prompts[idx];
  }
  return invoke<PromptItem>("prompt_use", { id });
}

export async function exportPrompts(): Promise<PromptItem[]> {
  if (!isTauriRuntime()) return readWebPrompts();
  return invoke<PromptItem[]>("prompt_export");
}

export async function importPrompts(
  prompts: PromptCreateInput[]
): Promise<number> {
  if (!isTauriRuntime()) {
    const existing = readWebPrompts();
    let count = 0;
    for (const p of prompts) {
      const now = new Date().toISOString();
      existing.unshift({
        id: ++webPromptId,
        name: p.name,
        content: p.content,
        tags: p.tags.join(","),
        useCount: 0,
        createdAt: now,
        updatedAt: now,
      });
      count++;
    }
    writeWebPrompts(existing);
    return count;
  }
  return invoke<number>("prompt_import", { prompts });
}

// ─── Session API ───

// In web-preview mode, sessions come from the Python backend via HTTP
// In Tauri mode, sessions come from Rust commands

const API_BASE = "/api";

export interface StartEmbeddedTerminalRequest {
  terminalId: string;
  sessionKey: string;
  command: string;
  commandKind: "resume" | "fork" | "shell";
  cwd: string | null;
  cols: number;
  rows: number;
}

export interface EmbeddedTerminalStarted {
  terminalId: string;
  cwd: string;
  processId?: number | null;
}

async function fetchJSON<T>(url: string, options?: RequestInit): Promise<T> {
  const response = await fetch(url, {
    ...options,
    headers: {
      "Content-Type": "application/json",
      ...options?.headers,
    },
  });
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  const data = await response.json();
  return data.data ?? data;
}

/** Append the backend's reason to a generic failure message. */
export function describeSaveError(fallback: string, error: unknown): string {
  const detail = typeof error === "string" ? error : error instanceof Error ? error.message : "";
  return detail ? `${fallback}: ${detail}` : fallback;
}

export const api = {
  // Dashboard
  async getDashboard(): Promise<DashboardSummary> {
    if (isTauriRuntime()) {
      return invoke<DashboardSummary>("dashboard_summary");
    }
    return fetchJSON<DashboardSummary>(`${API_BASE}/dashboard/summary`);
  },

  // Sessions
  async getSessions(platform: string, q: string = "", limit?: number, offset?: number, showArchived?: boolean): Promise<SessionListResult> {
    if (isTauriRuntime()) {
      const { codexMetadata, ...page } = await invoke<
        SessionListResult & { codexMetadata?: Record<string, CodexMetadata> }
      >("session_list", {
        platform,
        query: q || null,
        limit: limit ?? null,
        offset: offset ?? null,
        showArchived: showArchived ?? false,
      });
      if (platform === "codex" && codexMetadata) {
        const attach = (item: Session) => {
          const metadata = codexMetadata[item.sessionKey];
          if (metadata) {
            item.codexMetadata = metadata;
          }
          item.agentGroup?.children?.forEach(attach);
        };
        page.items.forEach(attach);
      }
      return page;
    }
    const params = q ? `?q=${encodeURIComponent(q)}` : "";
    const items = await fetchJSON<Session[]>(`${API_BASE}/platforms/${platform}/sessions${params}`);
    return {
      total: items.length,
      items,
      searchIndex: { supported: false, running: false, indexed: 0, total: 0 },
    };
  },

  async getSessionDetail(platform: string, sessionKey: string): Promise<SessionDetail> {
    if (isTauriRuntime()) {
      return invoke<SessionDetail>("session_detail", { platform, sessionKey });
    }
    const encodedKey = encodeURIComponent(sessionKey);
    const data = await fetchJSON<{ detail: SessionDetail }>(
      `${API_BASE}/platforms/${platform}/session-detail/${encodedKey}`
    );
    return data.detail ?? data;
  },

  async getExecutionOutput(platform: string, sessionKey: string, editTarget: string): Promise<string> {
    if (isTauriRuntime()) {
      return invoke<string>("session_execution_output", { platform, sessionKey, editTarget });
    }
    throw new Error("Execution output loading is not supported in web preview");
  },

  async getExecutionOutputs(platform: string, sessionKey: string, editTargets: string[]): Promise<Record<string, string>> {
    if (isTauriRuntime()) {
      return invoke<Record<string, string>>("session_execution_outputs", { platform, sessionKey, editTargets });
    }
    throw new Error("Execution output loading is not supported in web preview");
  },

  async launchSessionTerminal(command: string, cwd?: string | null): Promise<boolean> {
    if (isTauriRuntime()) {
      return invoke<boolean>("launch_session_terminal", { command, cwd: cwd ?? null });
    }
    throw new Error("Terminal launch is not supported in web preview");
  },

  async startEmbeddedTerminal(
    request: StartEmbeddedTerminalRequest
  ): Promise<EmbeddedTerminalStarted> {
    if (isTauriRuntime()) {
      return invoke<EmbeddedTerminalStarted>("start_embedded_terminal", { request });
    }
    throw new Error("Embedded terminals are only available in the desktop app");
  },

  async writeEmbeddedTerminal(
    terminalId: string,
    data: string,
    binary = false
  ): Promise<void> {
    if (isTauriRuntime()) {
      return invoke<void>("write_embedded_terminal", { terminalId, data, binary });
    }
    throw new Error("Embedded terminals are only available in the desktop app");
  },

  async resizeEmbeddedTerminal(
    terminalId: string,
    cols: number,
    rows: number
  ): Promise<void> {
    if (isTauriRuntime()) {
      return invoke<void>("resize_embedded_terminal", { terminalId, cols, rows });
    }
    throw new Error("Embedded terminals are only available in the desktop app");
  },

  async stopEmbeddedTerminal(terminalId: string, force: boolean): Promise<void> {
    if (isTauriRuntime()) {
      return invoke<void>("stop_embedded_terminal", { terminalId, force });
    }
    throw new Error("Embedded terminals are only available in the desktop app");
  },

  async listEditorTargets(): Promise<EditorTarget[]> {
    if (isTauriRuntime()) {
      return invoke<EditorTarget[]>("list_editor_targets");
    }
    return [];
  },

  async openPathInEditor(editorId: string, path: string): Promise<boolean> {
    if (isTauriRuntime()) {
      return invoke<boolean>("open_path_in_editor", { editorId, path });
    }
    throw new Error("Opening editors is not supported in web preview");
  },

  async setAlias(platform: string, sessionKey: string, title: string) {
    if (isTauriRuntime()) {
      return invoke("session_set_alias", { platform, sessionKey, title });
    }
    const encodedKey = encodeURIComponent(sessionKey);
    return fetchJSON(`${API_BASE}/platforms/${platform}/sessions/${encodedKey}/alias`, {
      method: "POST",
      body: JSON.stringify({ title }),
    });
  },

  async editMessage(
    platform: string,
    messageId: string,
    content: string,
    sessionKey: string,
    expectedContent?: string
  ) {
    if (isTauriRuntime()) {
      return invoke("session_edit_message", {
        platform,
        messageId,
        content,
        sessionKey,
        expectedContent: expectedContent ?? null,
      });
    }
    return fetchJSON(`${API_BASE}/platforms/${platform}/messages/${encodeURIComponent(messageId)}/edit`, {
      method: "POST",
      body: JSON.stringify({ content, sessionKey }),
    });
  },

  async eraseToolCall(platform: string, toolCallId: string, sessionKey: string) {
    if (isTauriRuntime()) {
      return invoke("session_erase_tool_call", { platform, toolCallId, sessionKey });
    }
    throw new Error("Tool call erasure is only available in the desktop app");
  },

  async eraseMessages(
    platform: string,
    sessionKey: string,
    targets: EraseTarget[]
  ): Promise<BatchEraseResult> {
    if (isTauriRuntime()) {
      return invoke("session_erase_messages", { platform, sessionKey, targets });
    }
    throw new Error("Batch erase is only available in the desktop app");
  },

  async getEditLog(platform: string, sessionKey: string): Promise<EditLogEntry[]> {
    if (isTauriRuntime()) {
      return invoke<EditLogEntry[]>("session_edit_log", { platform, sessionKey });
    }
    const encodedKey = encodeURIComponent(sessionKey);
    return fetchJSON<EditLogEntry[]>(`${API_BASE}/platforms/${platform}/sessions/${encodedKey}/edit-log`);
  },

  async restoreMessage(platform: string, editLogId: number, sessionKey: string) {
    if (isTauriRuntime()) {
      return invoke("session_restore_message", { platform, editLogId, sessionKey });
    }
    throw new Error("Restore not supported in web preview");
  },

  async deleteEditLog(platform: string, editLogId: number, sessionKey: string): Promise<boolean> {
    if (isTauriRuntime()) {
      return invoke<boolean>("session_delete_edit_log", { platform, editLogId, sessionKey });
    }
    throw new Error("Edit log deletion is not supported in web preview");
  },

  async clearEditLogs(platform: string, sessionKey: string): Promise<number> {
    if (isTauriRuntime()) {
      return invoke<number>("session_clear_edit_logs", { platform, sessionKey });
    }
    throw new Error("Edit log deletion is not supported in web preview");
  },

  /** Resolves to `null` when the user cancels the save dialog. */
  async exportRawJsonl(
    platform: string,
    sessionKey: string,
    defaultName: string
  ): Promise<RawJsonlExportResult | null> {
    if (isTauriRuntime()) {
      return invoke<RawJsonlExportResult | null>("session_export_raw_jsonl", {
        platform,
        sessionKey,
        defaultName,
      });
    }
    throw new Error("Raw JSONL export is only available in the desktop app");
  },

  /** Resolves to `false` when the user cancels the save dialog. */
  async exportMarkdown(defaultName: string, content: string): Promise<boolean> {
    return invoke<boolean>("session_export_markdown", { defaultName, content });
  },

  async probeJsonlImport(platform: string, inputPath: string): Promise<RawJsonlImportPreview> {
    if (isTauriRuntime()) {
      return invoke<RawJsonlImportPreview>("session_probe_jsonl_import", { platform, inputPath });
    }
    throw new Error("Raw JSONL import is only available in the desktop app");
  },

  async importRawJsonl(platform: string, inputPath: string): Promise<RawJsonlImportResult> {
    if (isTauriRuntime()) {
      return invoke<RawJsonlImportResult>("session_import_raw_jsonl", {
        platform,
        inputPath,
        conflictPolicy: "rename",
      });
    }
    throw new Error("Raw JSONL import is only available in the desktop app");
  },

  async toggleFlag(platform: string, sessionKey: string, flag: string): Promise<boolean> {
    if (isTauriRuntime()) {
      return invoke<boolean>("session_toggle_flag", { platform, sessionKey, flag });
    }
    return false;
  },

  async batchSetFlag(platform: string, sessionKeys: string[], flag: string, set: boolean): Promise<number> {
    if (isTauriRuntime()) {
      return invoke<number>("session_batch_set_flag", { platform, sessionKeys, flag, set });
    }
    return 0;
  },

  async checkUpdate(): Promise<UpdateInfo> {
    if (isTauriRuntime()) {
      return invoke<UpdateInfo>("check_update");
    }
    return {
      hasUpdate: false,
      currentVersion: "3.0.0",
      latestVersion: "3.0.0",
      releaseUrl: "",
      releaseNotes: "",
      publishedAt: "",
    };
  },
};
