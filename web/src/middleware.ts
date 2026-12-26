import { defineMiddleware } from "astro:middleware";
import { getSite, getTags } from "@utils/api-server";

const HTML_CACHE = "public, max-age=30, s-maxage=300, stale-if-error=604800";

function unavailable() {
	return new Response(
		'<!doctype html><html lang="zh-CN"><meta charset="utf-8"><title>暂时打不开</title><p>网站暂时打不开，请过一会儿再试。</p></html>',
		{
			status: 503,
			headers: {
				"Content-Type": "text/html; charset=utf-8",
				"Cache-Control": "no-store",
				"Retry-After": "30",
			},
		},
	);
}

/** Where a page of the previous site lives now. */
function movedTo(path: string) {
	const article = path.match(/^\/articles\/([^/]+)\/?$/);
	if (article) return `/posts/${article[1]}/`;
	return /^\/articles\/?$/.test(path) ? "/archive/" : null;
}

export const onRequest = defineMiddleware(async (context, next) => {
	const { pathname } = context.url;
	const moved = movedTo(pathname);
	if (moved) return context.redirect(moved, 308);

	try {
		const [site, tags] = await Promise.all([getSite(), getTags()]);
		context.locals.site = site;
		context.locals.tags = tags;
		const response = await next();
		if (!response.headers.has("Cache-Control")) {
			const cacheable =
				response.status === 200 && !pathname.startsWith("/console");
			response.headers.set(
				"Cache-Control",
				cacheable ? HTML_CACHE : "no-store",
			);
		}
		return response;
	} catch (error) {
		console.error(`${pathname}:`, error);
		return unavailable();
	}
});
