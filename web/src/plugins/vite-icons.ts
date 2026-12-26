import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type { IconifyJSON } from "@iconify/svelte";
import { getIcons } from "@iconify/utils";
import type { AstroUserConfig } from "astro";

type Plugin = Extract<
	NonNullable<NonNullable<AstroUserConfig["vite"]>["plugins"]>[number],
	{ name: string }
>;

const SETS = ["material-symbols", "fa6-brands", "fa6-regular", "fa6-solid"];
const USED = new RegExp(`["'](${SETS.join("|")}):([a-z0-9-]+)["']`, "g");

/**
 * Bundles the icons the Svelte components name. `@iconify/svelte` would
 * otherwise ask api.iconify.design for each of them in the visitor's browser.
 */
export function bundledIcons(): Plugin {
	const id = "virtual:icons";
	return {
		name: "bundled-icons",
		resolveId: (source) => (source === id ? `\0${id}` : undefined),
		load(source) {
			if (source !== `\0${id}`) return;
			const used = new Map<string, Set<string>>();
			const files = readdirSync("src", { recursive: true, encoding: "utf8" });
			for (const file of files.filter((name) => /\.(svelte|ts)$/.test(name))) {
				const text = readFileSync(join("src", file), "utf8");
				for (const [, set, name] of text.matchAll(USED)) {
					used.set(set, (used.get(set) ?? new Set()).add(name));
				}
			}
			const collections = [...used].map(([set, names]) => {
				const all: IconifyJSON = JSON.parse(
					readFileSync(`node_modules/@iconify-json/${set}/icons.json`, "utf8"),
				);
				const picked = getIcons(all, [...names]);
				if (!picked || picked.not_found?.length) {
					this.error(`Unknown ${set} icons: ${picked?.not_found ?? "all"}`);
				}
				return picked;
			});
			return `export default ${JSON.stringify(collections)}`;
		},
	};
}
