/// <reference types="astro/client" />

declare namespace App {
	interface Locals {
		tags: import("./types/api").Tag[];
		site: import("./types/api").SiteInfo;
	}
}

declare module "virtual:icons" {
	const collections: import("@iconify/svelte").IconifyJSON[];
	export default collections;
}
