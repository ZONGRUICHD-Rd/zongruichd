import iconSets from "virtual:icons";
import LanguageSwitch from "@components/LanguageSwitch.svelte";
import LightDarkSwitch from "@components/LightDarkSwitch.svelte";
import Search from "@components/Search.svelte";
import { addCollection } from "@iconify/svelte";
import { publicApi } from "@utils/api-client";
import { type Component, mount, unmount } from "svelte";

for (const icons of iconSets) addCollection(icons);

// Astro's own `client:*` islands put inline scripts into the page, which the
// Content-Security-Policy forbids. A custom element does the same job.
/** Part of every page. */
const usual = { Search, LanguageSwitch, LightDarkSwitch };
const others = {
	Comments: () => import("@components/Comments.svelte"),
	Console: () => import("../console/Console.svelte"),
};
export type IslandName = keyof typeof usual | keyof typeof others;

class SvelteIsland extends HTMLElement {
	app: Record<string, unknown> | null = null;

	async connectedCallback() {
		const { name, props } = this.dataset;
		const component =
			usual[name as keyof typeof usual] ??
			(await others[name as keyof typeof others]()).default;
		if (!this.isConnected || this.app) return;
		this.app = mount(component as Component, {
			target: this,
			props: JSON.parse(props ?? "{}"),
		});
	}

	disconnectedCallback() {
		if (this.app) unmount(this.app);
		this.app = null;
	}
}

let siteVisit: ReturnType<typeof publicApi.visitSite> | undefined;

/** A page rendered in advance may never be seen. */
const seen = new Promise<void>((resolve) => {
	if ((document as { prerendering?: boolean }).prerendering) {
		document.addEventListener("prerenderingchange", () => resolve(), {
			once: true,
		});
	} else resolve();
});

/** Counts this visit, then shows how many people have been here. */
class VisitCount extends HTMLElement {
	async connectedCallback() {
		const { article } = this.dataset;
		await seen;
		siteVisit ??= publicApi.visitSite();
		try {
			const stats = await (article
				? publicApi.visitArticle(article)
				: siteVisit);
			const slot = this.querySelector("[data-count]");
			if (slot) slot.textContent = String(stats.uniqueVisitors);
			this.hidden = false;
		} catch {
			// The page is fine without the number.
		}
	}
}

customElements.define("svelte-island", SvelteIsland);
customElements.define("visit-count", VisitCount);
