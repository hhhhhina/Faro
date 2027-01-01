export type SnippetClientId = "universal" | "dsh" | "workbuddy" | "cli";

export const AGENT_PROMPT_TEXT =
  "请连接 Faro（faro mcp），调用 list_ai_inbox 查看并处理我的待办委托单。";

export const MCP_STDIO_SNIPPET = JSON.stringify(
  {
    mcpServers: {
      faro: {
        command: "faro",
        args: ["mcp"],
      },
    },
  },
  null,
  2,
);

export const MCP_CLIENT_TABS: ReadonlyArray<{
  id: SnippetClientId;
  label: string;
  hint: string;
  snippet: string;
}> = [
  {
    id: "universal",
    label: "通用 MCP",
    hint: "适用于 Antigravity / Claude Desktop / Cursor 等支持 stdio JSON 的客户端",
    snippet: MCP_STDIO_SNIPPET,
  },
  {
    id: "dsh",
    label: "DSH",
    hint: "未在仓库中检测到 DSH 专属路径约定，请粘贴至 DSH 的 MCP stdio 配置（command: faro, args: [\"mcp\"]）",
    snippet: MCP_STDIO_SNIPPET,
  },
  {
    id: "workbuddy",
    label: "WorkBuddy",
    hint: "未在仓库中检测到 WorkBuddy 专属路径约定，请粘贴至 WorkBuddy 的 MCP stdio 配置（command: faro, args: [\"mcp\"]）",
    snippet: MCP_STDIO_SNIPPET,
  },
  {
    id: "cli",
    label: "CLI / Codex",
    hint: "终端直接启动 / 查看状态，或写入 ~/.codex/config.toml",
    snippet: `# 终端直接启动 / 查看状态\nfaro mcp\nfaro ai status\n\n# Codex (~/.codex/config.toml)\n[mcp_servers.faro]\ncommand = "faro"\nargs = ["mcp"]`,
  },
];

export function formatErrorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}
