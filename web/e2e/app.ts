/** A stand-in for an MCP server on the computer of a user, which a command starts. */
import { createInterface } from "node:readline";

const tools = ["run_code", "render"].map((name) => ({
  name,
  description: `Does ${name}`,
  inputSchema: { type: "object" },
}));

interface Message {
  id?: number;
  method: string;
  params?: { name?: string; protocolVersion?: string };
}

const answer = ({ method, params }: Message): object => {
  if (method === "initialize") {
    return {
      protocolVersion: params?.protocolVersion,
      capabilities: { tools: {} },
      serverInfo: { name: "app", version: "1" },
    };
  }
  if (method === "tools/list") {
    return { tools };
  }
  return { content: [{ type: "text", text: `${params?.name} ran` }] };
};

for await (const line of createInterface({ input: process.stdin })) {
  const message = JSON.parse(line) as Message;
  // Notifications have no id and get no answer.
  if (message.id !== undefined) {
    const result = answer(message);
    console.log(JSON.stringify({ jsonrpc: "2.0", id: message.id, result }));
  }
}
