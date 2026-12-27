import { LANGUAGES, type Language } from "@/i18n";
import type { Translations } from "@/types/api";

export { LANGUAGES, type Language };

type Item<T> = { translations?: Partial<Translations<T>> };

/** Makes room for every translation, so that a form can edit it. */
export function fill<I extends object, T extends object>(
	item: I,
	blank: () => T,
): I & { translations: Translations<T> } {
	const { translations } = item as Item<T>;
	return {
		...item,
		translations: {
			"zh-Hant": { ...blank(), ...translations?.["zh-Hant"] },
			en: { ...blank(), ...translations?.en },
		},
	};
}

/**
 * What a form edits: the original, which has at least the fields the form
 * asks it for, or one translation of a filled item.
 */
export function inLanguage<T>(item: Item<T>, language: Language): T {
	const translation =
		language === "zh-CN" ? undefined : item.translations?.[language];
	return translation ?? (item as T);
}
