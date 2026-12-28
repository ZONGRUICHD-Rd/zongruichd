// Pages are loaded before the click, so that they open at once. Browsers with
// speculation rules do it on their own, see pages/speculation-rules.json.ts.

const others = [
	'[href^="/console"]',
	'[href^="/api/"]',
	'[href^="/assets/"]',
	'[href$=".xml"]',
	"[target]",
	"[download]",
	"[aria-current]",
];
/** Links to other pages of the site. */
export const PAGES = `a[href^="/"]:not(${others.join(", ")})`;
export const MENU = `.header nav ${PAGES}`;

/** For the other browsers: puts the pages into the cache. */
export function prefetchPages() {
	if (HTMLScriptElement.supports?.("speculationrules")) return;
	const { connection } = navigator as { connection?: { saveData?: boolean } };
	if (connection?.saveData) return;

	const asked = new Set<string>();
	const load = (link: HTMLAnchorElement) => {
		if (asked.has(link.pathname)) return;
		asked.add(link.pathname);
		fetch(link.href, { priority: "low" }).catch(() => {});
	};
	const point = ({ target }: Event) => {
		const link = (target as Element).closest<HTMLAnchorElement>(PAGES);
		if (link) load(link);
	};
	addEventListener("pointerover", point, { passive: true });
	addEventListener("touchstart", point, { passive: true });
	addEventListener("focusin", point);
	addEventListener("load", () => {
		for (const link of document.querySelectorAll<HTMLAnchorElement>(MENU)) {
			load(link);
		}
	});
}
