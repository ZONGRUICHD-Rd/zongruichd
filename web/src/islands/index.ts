import iconSets from "virtual:icons";
import { addCollection } from "@iconify/svelte";
import { publicApi } from "@utils/api-client";
import { type Component, mount, unmount } from "svelte";

for (const icons of iconSets) addCollection(icons);

// Astro's own `client:*` islands put inline scripts into the page, which the
// Content-Security-Policy forbids. A custom element does the same job, also for
// the parts of the page that swup replaces.
const components = {
	Search: () => import("@components/Search.svelte"),
	LightDarkSwitch: () => import("@components/LightDarkSwitch.svelte"),
	DisplaySettings: () => import("@components/widget/DisplaySettings.svelte"),
	Comments: () => import("@components/Comments.svelte"),
	Console: () => import("../console/Console.svelte"),
};
export type IslandName = keyof typeof components;

class SvelteIsland extends HTMLElement {
	app: Record<string, unknown> | null = null;

	async connectedCallback() {
		const { name, props } = this.dataset;
		const module = await components[name as IslandName]();
		if (!this.isConnected || this.app) return;
		this.app = mount(module.default as Component, {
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

/** Counts this visit, then shows how many people have been here. */
class VisitCount extends HTMLElement {
	async connectedCallback() {
		const { article } = this.dataset;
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
