// A scripted OpenAI-compatible chat endpoint on loopback, for CI checks of the
// bundled Agent: no account, no network, no real model. The Agent reaches it as
// a writer's own model endpoint (Settings > Agent, Pi). Its one script: the
// first request is answered with one call of Pi's `write` tool per scripted
// file, and the request after their results with a closing sentence. A request
// without the scripted key is refused, as a hosted endpoint would. It proves
// the host and the service run a whole turn, never that a model follows
// instructions.
import { createServer } from "node:http";

export const FAKE_MODEL_ID = "lattice-e2e-model";
export const FAKE_REPLY = "I changed the file as scripted.";

const chunk = (delta, finishReason = null) => ({
  id: "chatcmpl-e2e", object: "chat.completion.chunk", created: 0, model: FAKE_MODEL_ID,
  choices: [{ index: 0, delta, finish_reason: finishReason }],
});

/** The streamed answer to one request, as the server-sent events OpenAI's SDK reads. */
function scriptedAnswer(messages, { writes }) {
  const afterTool = messages.some((message) => message.role === "tool");
  const chunks = afterTool
    ? [chunk({ role: "assistant", content: FAKE_REPLY }), chunk({}, "stop")]
    : [
      chunk({
        role: "assistant",
        tool_calls: writes.map(({ file, content }, index) => ({ index, id: `call_e2e_write_${index}`, type: "function",
          function: { name: "write", arguments: JSON.stringify({ path: file, content }) } })),
      }),
      chunk({}, "tool_calls"),
    ];
  chunks.push({ id: "chatcmpl-e2e", object: "chat.completion.chunk", created: 0, model: FAKE_MODEL_ID, choices: [],
    usage: { prompt_tokens: 10, completion_tokens: 5, total_tokens: 15 } });
  return `${chunks.map((value) => `data: ${JSON.stringify(value)}\n\n`).join("")}data: [DONE]\n\n`;
}

/** Listens on a free loopback port; `baseUrl` is what a model endpoint is given, `requests` what arrived. */
export async function startFakeModelEndpoint(script) {
  const requests = [];
  const server = createServer((request, response) => {
    const url = new URL(request.url, "http://127.0.0.1");
    if (request.method === "GET" && url.pathname.endsWith("/models")) {
      response.writeHead(200, { "content-type": "application/json" });
      response.end(JSON.stringify({ object: "list", data: [{ id: FAKE_MODEL_ID, object: "model" }] }));
      return;
    }
    let body = "";
    request.on("data", (bytes) => { body += bytes; });
    request.on("end", () => {
      if (script.apiKey && request.headers.authorization !== `Bearer ${script.apiKey}`) {
        requests.push({ path: url.pathname, unauthorized: true });
        response.writeHead(401, { "content-type": "application/json" });
        response.end(JSON.stringify({ error: { message: "Incorrect API key provided." } }));
        return;
      }
      if (request.method !== "POST" || !url.pathname.endsWith("/chat/completions")) {
        requests.push({ path: url.pathname, ignored: true });
        response.writeHead(404, { "content-type": "application/json" });
        response.end(JSON.stringify({ error: { message: `No route ${url.pathname}` } }));
        return;
      }
      const parsed = JSON.parse(body || "{}");
      requests.push({ path: url.pathname, model: parsed.model, messages: parsed.messages ?? [], tools: (parsed.tools ?? []).map((tool) => tool.function?.name) });
      response.writeHead(200, { "content-type": "text/event-stream", "cache-control": "no-cache" });
      response.end(scriptedAnswer(parsed.messages ?? [], script));
    });
  });
  await new Promise((done, fail) => { server.once("error", fail); server.listen(0, "127.0.0.1", done); });
  const { port } = server.address();
  return {
    baseUrl: `http://127.0.0.1:${port}/v1`,
    requests,
    close: () => new Promise((done) => { server.close(done); server.closeAllConnections?.(); }),
  };
}
