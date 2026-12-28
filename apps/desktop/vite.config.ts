import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import net from "node:net";

// Development only: lets the UI run in a normal browser against a real daemon.
// The packaged app talks to the socket from Rust and never uses this.
function daemonBridge(): Plugin {
  return {
    name: "nosysnooper-dev-bridge",
    apply: "serve",
    configureServer(server) {
      server.middlewares.use("/__ipc", (req, res) => {
        const dir = process.env.NOSYSNOOPER_RUNTIME_DIR ?? `${process.env.XDG_RUNTIME_DIR}/nosysnooper`;
        // A custom header forces a preflight, so other web pages cannot call this.
        if (req.method !== "POST" || req.headers["x-nosysnooper"] !== "dev") return void res.writeHead(403).end();
        let body = "";
        req.on("data", (c) => (body += c));
        req.on("end", () => {
          let out = "";
          const sock = net.connect(`${dir}/daemon.sock`, () => sock.write(JSON.stringify(JSON.parse(body)) + "\n"));
          sock.on("data", (d) => {
            out += d;
            if (out.endsWith("\n")) sock.end();
          });
          sock.on("end", () => res.end(out));
          sock.on("error", () => res.writeHead(502).end());
        });
      });
    },
  };
}

export default defineConfig({
  plugins: [react(), daemonBridge()],
  clearScreen: false,
  server: { port: 1420, strictPort: true, host: "127.0.0.1" },
});
