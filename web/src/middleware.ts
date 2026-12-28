import { defineMiddleware } from "astro:middleware";
import { getSite, hasGallery } from "@utils/api-server";
import type { APIContext } from "astro";
import {
	isLanguage,
	LANGUAGE_COOKIE,
	type Language,
	languageFor,
	textIn,
} from "@/i18n";

// Long enough for a page loaded in advance to be still there at the click.
const HTML_CACHE =
	"public, max-age=60, s-maxage=300, stale-while-revalidate=600, stale-if-error=604800";

function unavailable(language: Language) {
	const text = textIn(language);
	return new Response(
		`<!doctype html><html lang="${language}"><meta charset="utf-8"><title>${text.unavailableTitle}</title><p>${text.unavailable}</p></html>`,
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
	if (/^\/articles\/?$/.test(path)) return "/archive/";
	// The home page introduces its owner.
	return /^\/about\/?$/.test(path) ? "/" : null;
}

/** The language of a page; the console has only the original one. */
function languageOf({ cookies, request, url }: APIContext): Language {
	if (url.pathname.startsWith("/console")) return "zh-CN";
	const chosen = [
		// nginx has already worked it out.
		request.headers.get("X-ZR-Language"),
		cookies.get(LANGUAGE_COOKIE)?.value,
	];
	return (
		chosen.find(isLanguage) ??
		languageFor(request.headers.get("Accept-Language"))
	);
}

export const onRequest = defineMiddleware(async (context, next) => {
	const { pathname } = context.url;
	const moved = movedTo(pathname);
	if (moved) return context.redirect(moved, 308);

	const language = languageOf(context);
	context.locals.language = language;
	context.locals.text = textIn(language);
	try {
		const [site, gallery] = await Promise.all([
			getSite(language),
			hasGallery(),
		]);
		context.locals.site = site;
		context.locals.hasGallery = gallery;
		const response = await next();
		if (!response.headers.has("Cache-Control")) {
			const cacheable =
				response.status === 200 && !pathname.startsWith("/console");
			response.headers.set(
				"Cache-Control",
				cacheable ? HTML_CACHE : "no-store",
			);
		}
		response.headers.set("Speculation-Rules", '"/speculation-rules.json"');
		// Every language has the same address.
		response.headers.set("Vary", "Accept-Language, Cookie");
		return response;
	} catch (error) {
		console.error(`${pathname}:`, error);
		return unavailable(language);
	}
});
