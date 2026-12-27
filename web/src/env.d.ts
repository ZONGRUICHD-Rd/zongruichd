/// <reference types="astro/client" />

declare namespace App {
	interface Locals {
		hasGallery: boolean;
		language: import("./i18n").Language;
		text: import("./i18n").Text;
		site: import("./types/api").SiteInfo;
	}
}

declare module "virtual:icons" {
	const collections: import("@iconify/svelte").IconifyJSON[];
	export default collections;
}
