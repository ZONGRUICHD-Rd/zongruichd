import node from "@astrojs/node";
import svelte from "@astrojs/svelte";
import { defineConfig, passthroughImageService } from "astro/config";
import { apiProxy } from "./src/plugins/api-proxy.ts";
import { bundledIcons } from "./src/plugins/vite-icons.ts";

const api = process.env.ZR_API_ORIGIN ?? "http://127.0.0.1:18232";

// https://astro.build/config
export default defineConfig({
	site: process.env.ZR_PUBLIC_BASE_URL ?? "https://zongruichd.cn",
	base: "/",
	trailingSlash: "always",
	output: "server",
	adapter: node({ mode: "standalone" }),
	server: { host: "127.0.0.1", port: 4321 },
	devToolbar: { enabled: false },
	// The default drops the spaces between words and links on separate lines.
	compressHTML: true,
	// Images come ready-made from the API.
	image: { service: passthroughImageService() },
	integrations: [svelte()],
	vite: {
		plugins: [bundledIcons(), apiProxy(api)],
		build: {
			// The Content-Security-Policy allows no inline scripts.
			assetsInlineLimit: 0,
		},
		// Leaves nothing in dist/server that needs node_modules.
		ssr: { noExternal: process.argv.includes("build") ? true : undefined },
	},
});
