import type { APIRoute } from "astro";
import { MENU, PAGES } from "@/prefetch";

/** Which pages a browser may load, or even render, before the click. */
const rules = {
	prefetch: [
		{ where: { selector_matches: MENU }, eagerness: "immediate" },
		{ where: { selector_matches: PAGES }, eagerness: "moderate" },
	],
	prerender: [{ where: { selector_matches: PAGES }, eagerness: "moderate" }],
};

export const GET: APIRoute = () =>
	new Response(JSON.stringify(rules), {
		headers: {
			"Content-Type": "application/speculationrules+json",
			"Cache-Control": "public, max-age=86400, stale-while-revalidate=604800",
		},
	});
