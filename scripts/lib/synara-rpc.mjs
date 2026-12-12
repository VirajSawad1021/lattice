// One request to the bundled Agent service over its WebSocket, the way the
// host asks for the shell snapshot (src-tauri/lattice-core/src/synara/live_turns.rs):
// negotiate the protocol revision, open the socket with the launch's token,
// send one `Request` and read its `Exit`. CI checks use it for what the
// service has no HTTP route for.
const PROTOCOL = [["x-synara-client-build", "lattice-e2e"], ["x-synara-protocol-epoch", "1"], ["x-synara-protocol-revision", "3"]];

export async function synaraRequest({ origin, token }, tag, payload = {}, { timeoutMs = 120_000 } = {}) {
  const negotiate = new URL("/ws/negotiate", origin);
  for (const [name, value] of PROTOCOL) {
    if (name === "x-synara-protocol-revision") {
      negotiate.searchParams.set("x-synara-protocol-min-revision", value);
      negotiate.searchParams.set("x-synara-protocol-max-revision", value);
    } else negotiate.searchParams.set(name, value);
  }
  const negotiated = await fetch(negotiate);
  if (!negotiated.ok) throw new Error(`Agent protocol negotiation failed: ${negotiated.status}`);
  const { serverInstanceId } = await negotiated.json();
  const url = new URL("/ws", origin);
  url.protocol = "ws:";
  url.searchParams.set("token", token);
  for (const [name, value] of PROTOCOL) url.searchParams.set(name, value);
  url.searchParams.set("x-synara-server-instance", serverInstanceId);
  return await new Promise((resolve, reject) => {
    const socket = new WebSocket(url);
    const timer = setTimeout(() => { socket.close(); reject(new Error(`Agent request ${tag} timed out`)); }, timeoutMs);
    const finish = (settle, value) => { clearTimeout(timer); socket.close(); settle(value); };
    socket.addEventListener("open", () => socket.send(JSON.stringify({ _tag: "Request", id: "1", tag, payload, headers: [] })));
    socket.addEventListener("error", () => finish(reject, new Error(`Agent socket for ${tag} failed`)));
    socket.addEventListener("message", ({ data }) => {
      let message;
      try { message = JSON.parse(String(data)); } catch { return; }
      if (message._tag !== "Exit" || message.requestId !== "1") return;
      if (message.exit?._tag === "Success") finish(resolve, message.exit.value);
      else finish(reject, new Error(`Agent request ${tag} failed: ${JSON.stringify(message.exit).slice(0, 500)}`));
    });
  });
}
