import en from "./en";
import zhCN from "./zh-CN";
import zhHant from "./zh-Hant";

export type Text = Omit<typeof zhCN, "readers" | "visitors"> & {
	readers: string[];
	visitors: string[];
};

/** Every language of the public pages, by the name it calls itself. */
export const LANGUAGES = {
	"zh-CN": "简体中文",
	"zh-Hant": "繁體中文",
	en: "English",
};
export type Language = keyof typeof LANGUAGES;

/** Holds a visitor's own choice. Without it, the device decides. */
export const LANGUAGE_COOKIE = "zr_lang";

const TEXTS: Record<Language, Text> = {
	"zh-CN": zhCN,
	"zh-Hant": zhHant,
	en,
};
export const textIn = (language: Language) => TEXTS[language];

export function isLanguage(
	value: string | null | undefined,
): value is Language {
	return !!value && Object.hasOwn(LANGUAGES, value);
}

/**
 * The first language of the device that the site has, else English. Whoever
 * names none (search engines, mostly) gets the original.
 *
 * nginx decides the same way, in deploy/nginx/zongrui.org.conf, because its
 * cache has to keep the languages apart. Change both together.
 */
export function languageFor(accepted: string | null): Language {
	if (!accepted) return "zh-CN";
	for (const entry of accepted.split(",")) {
		const tag = entry.trim();
		if (/^zh-(hant|tw|hk|mo)\b/i.test(tag)) return "zh-Hant";
		if (/^zh\b/i.test(tag)) return "zh-CN";
		if (/^en\b/i.test(tag)) return "en";
	}
	return "en";
}
