export type SnippetClientId =
  | "antigravity"
  | "claude"
  | "cursor"
  | "codex"
  | "cherry-studio"
  | "trae"
  | "lingma"
  | "cline"
  | "cli";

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
    id: "antigravity",
    label: "Antigravity",
    hint: "写入 Antigravity MCP 配置（使用 faro mcp stdio 传输）",
    snippet: MCP_STDIO_SNIPPET,
  },
  {
    id: "claude",
    label: "Claude",
    hint: "写入 claude_desktop_config.json（使用 faro mcp stdio 传输）",
    snippet: MCP_STDIO_SNIPPET,
  },
  {
    id: "cursor",
    label: "Cursor",
    hint: "写入 .cursor/mcp.json（使用 faro mcp stdio 传输）",
    snippet: MCP_STDIO_SNIPPET,
  },
  {
    id: "codex",
    label: "Codex",
    hint: "写入 ~/.codex/config.toml（使用 faro mcp stdio 传输）",
    snippet: `[mcp_servers.faro]\ncommand = "faro"\nargs = ["mcp"]`,
  },
  {
    id: "cherry-studio",
    label: "Cherry Studio",
    hint: "设置 → MCP 服务器 → 从 JSON 导入（或手动添加 stdio 命令 faro，参数 mcp）",
    snippet: MCP_STDIO_SNIPPET,
  },
  {
    id: "trae",
    label: "Trae",
    hint: "Trae 设置 → MCP → 添加手动配置（粘贴下方 JSON，stdio 传输）",
    snippet: MCP_STDIO_SNIPPET,
  },
  {
    id: "lingma",
    label: "通义灵码",
    hint: "通义灵码 MCP 服务配置（添加 stdio 服务，命令 faro，参数 [\"mcp\"]）",
    snippet: MCP_STDIO_SNIPPET,
  },
  {
    id: "cline",
    label: "Cline / 通用",
    hint: "写入 cline_mcp_settings.json 或任何支持 stdio MCP 的国产/开源客户端",
    snippet: MCP_STDIO_SNIPPET,
  },
  {
    id: "cli",
    label: "CLI 命令",
    hint: "在终端直接启动 MCP 或查看 AI 工作台收件箱",
    snippet: `faro mcp\n# 或查看委托单 / 提案状态：\nfaro ai status`,
  },
];

export function formatErrorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}
