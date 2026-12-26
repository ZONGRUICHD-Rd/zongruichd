import type { NavBarConfig, SiteConfig } from "./types/config";
import { LinkPreset } from "./types/config";

// Name, avatar, links, theme colour and the like are edited in the console and
// come from the API. What stays here only changes together with the code.

export const siteConfig: SiteConfig = {
	lang: "zh_CN", // Language code, e.g. 'en', 'zh_CN', 'ja', etc.
	themeColor: {
		fixed: false, // Hide the theme color picker for visitors
	},
	banner: {
		enable: false,
		src: "", // An address, or a path in the /public directory
		position: "center", // Equivalent to object-position, only supports 'top', 'center', 'bottom'. 'center' by default
		credit: {
			enable: false, // Display the credit text of the banner image
			text: "", // Credit text to be displayed
			url: "", // (Optional) URL link to the original artwork or artist's page
		},
	},
	toc: {
		enable: true, // Display the table of contents on the right side of the post
		depth: 2, // Maximum heading depth to show in the table, from 1 to 3
	},
};

export const navBarConfig: NavBarConfig = {
	links: [
		LinkPreset.Home,
		LinkPreset.Archive,
		{ name: "作品", url: "/projects/" },
		{ name: "图库", url: "/gallery/" },
		LinkPreset.About,
	],
};
