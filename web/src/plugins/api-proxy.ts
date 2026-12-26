import { type IncomingMessage, request, type ServerResponse } from "node:http";
import type { AstroUserConfig } from "astro";

type Plugin = NonNullable<
	NonNullable<AstroUserConfig["vite"]>["plugins"]
>[number];

const PATHS = /^\/(api\/|media\/|(articles\/)?rss\.xml$|sitemap\.xml$)/;

/**
 * Sends the API's addresses to it during development, as nginx does on the
 * server. Vite's own proxy comes too late: Astro answers 404 to addresses
 * without a trailing slash before it.
 */
export function apiProxy(origin: string): Plugin {
	return {
		name: "api-proxy",
		apply: "serve",
		configureServer(server) {
			return () => {
				server.middlewares.stack.unshift({
					route: "",
					handle(
						req: IncomingMessage & { originalUrl?: string },
						res: ServerResponse,
						next: () => void,
					) {
						const url = req.originalUrl ?? "/";
						if (!PATHS.test(url.split("?")[0])) return next();
						const { method, headers } = req;
						const upstream = request(
							new URL(url, origin),
							{ method, headers },
							(reply) => {
								res.writeHead(reply.statusCode ?? 502, reply.headers);
								reply.pipe(res);
							},
						);
						upstream.on("error", () => {
							res.writeHead(502).end("The API is not running.");
						});
						req.pipe(upstream);
					},
				});
			};
		},
	};
}
