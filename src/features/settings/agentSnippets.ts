export interface McpSnippet {
  id: string;
  label: string;
  filename: string;
  note: string;
  code: string;
}

export type ClientProfile = "full" | "lab" | "reports";

export interface SnippetInput {
  profile?: ClientProfile;
  command: string;
  discoveryPath: string;
}

export function tokenHandlingNote(discoveryPath: string): string {
  return `Beholder reads the token from ${discoveryPath} (mode 0600). Keep this file private.`;
}

export function buildMcpSnippets(input: SnippetInput): McpSnippet[] {
  const { command, profile } = input;
  const args = profile === "reports" ? ["--lab-read-only"] : profile === "lab" ? ["--lab-only"] : undefined;
  const mcpServers = JSON.stringify(
    { mcpServers: { beholder: { command, args } } },
    null,
    2,
  );
  return [
    {
      id: "generic",
      label: "Generic MCP",
      filename: "mcp.json",
      note: `Add this entry to a client that supports local MCP servers over stdio.`,
      code: mcpServers,
    },
    {
      id: "claude-code",
      label: "Claude Code",
      filename: ".mcp.json",
      note: "Save as .mcp.json in the project root, or add the entry to ~/.claude.json.",
      code: mcpServers,
    },
    {
      id: "cursor",
      label: "Cursor",
      filename: ".cursor/mcp.json",
      note: "Save as .cursor/mcp.json in the project root.",
      code: mcpServers,
    },
    {
      id: "opencode",
      label: "OpenCode",
      filename: "opencode.json",
      note: "Save as opencode.json in the project root or ~/.config/opencode/opencode.json.",
      code: JSON.stringify(
        {
          $schema: "https://opencode.ai/config.json",
          mcp: {
            beholder: {
              type: "local",
              command: [command, ...(args ?? [])],
              enabled: true,
            },
          },
        },
        null,
        2,
      ),
    },
  ];
}
