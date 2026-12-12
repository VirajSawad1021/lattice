// Intent (LATT-286 windows-agent): the installed-app check runs a whole Agent
// turn against this endpoint, so its two-step script must hold: a `write` tool
// call per scripted file first, a closing sentence after the tool results, and
// a refusal of a request without the scripted key.
import { afterEach, describe, expect, it } from "vitest";
import { FAKE_REPLY, startFakeModelEndpoint } from "./fake-model-endpoint.mjs";

let endpoint;
afterEach(async () => { await endpoint?.close(); });

const events = (text) => text.split("\n\n").filter((part) => part.startsWith("data: ") && !part.includes("[DONE]"))
  .map((part) => JSON.parse(part.slice(6)));
const ask = async (messages, headers = {}) => {
  const response = await fetch(`${endpoint.baseUrl}/chat/completions`, {
    method: "POST", headers: { "content-type": "application/json", ...headers },
    body: JSON.stringify({ model: "m", stream: true, messages, tools: [{ type: "function", function: { name: "write" } }] }),
  });
  return events(await response.text());
};

describe("fake model endpoint", () => {
  it("answers a first request with a write call per scripted file", async () => {
    endpoint = await startFakeModelEndpoint({ writes: [{ file: "refs.bib", content: "@misc{a}\n" }, { file: "main.tex", content: "x" }] });
    const chunks = await ask([{ role: "user", content: "fix" }]);
    const calls = chunks[0].choices[0].delta.tool_calls;
    expect(calls.map((call) => call.function.name)).toEqual(["write", "write"]);
    expect(calls.map((call) => JSON.parse(call.function.arguments))).toEqual([
      { path: "refs.bib", content: "@misc{a}\n" }, { path: "main.tex", content: "x" }]);
    expect(chunks[1].choices[0].finish_reason).toBe("tool_calls");
    expect(endpoint.requests[0].tools).toEqual(["write"]);
  });

  it("closes with text once a tool result arrived", async () => {
    endpoint = await startFakeModelEndpoint({ writes: [{ file: "refs.bib", content: "x" }] });
    const chunks = await ask([{ role: "user", content: "fix" }, { role: "tool", content: "ok", tool_call_id: "c" }]);
    expect(chunks[0].choices[0].delta.content).toBe(FAKE_REPLY);
    expect(chunks[1].choices[0].finish_reason).toBe("stop");
  });

  it("refuses a request that lacks the scripted key", async () => {
    endpoint = await startFakeModelEndpoint({ apiKey: "k", writes: [] });
    const refused = await fetch(`${endpoint.baseUrl}/chat/completions`, { method: "POST", body: "{}" });
    expect(refused.status).toBe(401);
    const chunks = await ask([{ role: "user", content: "fix" }], { authorization: "Bearer k" });
    expect(chunks.length).toBeGreaterThan(0);
  });
});
