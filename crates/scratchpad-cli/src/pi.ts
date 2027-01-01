// Scratchpad project integration. Only the final assistant text goes to the local CLI.
import { execFileSync } from "node:child_process";
import type { ExtensionAPI, ExtensionContext } from "@earendil-works/pi-coding-agent";

export default function scratchpad(pi: ExtensionAPI) {
  const [bin, ...args] = __SCRATCHPAD_ARGS__;
  function hook(ctx: ExtensionContext, hook_event_name: string, last_assistant_message?: string) {
    const input = JSON.stringify({session_id: ctx.sessionManager.getSessionId(), hook_event_name, last_assistant_message});
    try {
      return JSON.parse(execFileSync(bin, args, {cwd: ctx.cwd, input, encoding: "utf8", timeout: 5000, stdio: "pipe"}));
    } catch {
      ctx.ui.notify("Scratchpad unavailable. Check the task and run scratchpad doctor.", "warning");
    }
  }
  pi.on("before_agent_start", async (_event, ctx) => {
    const content = hook(ctx, "SessionStart")?.hookSpecificOutput?.additionalContext;
    if (content) return {message: {customType: "scratchpad", content, display: false}};
  });
  pi.on("agent_end", async (event, ctx) => {
    const last = event.messages.at(-1);
    if (last?.role !== "assistant" || last.stopReason !== "stop") return;
    const text = last.content.filter(part => part.type === "text").map(part => part.text).join("\n");
    const result = hook(ctx, "Stop", text);
    if (result?.systemMessage) ctx.ui.notify(result.systemMessage, "warning");
  });
}
