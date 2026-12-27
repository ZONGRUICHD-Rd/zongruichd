// For scripts in the browser: the page says which language it is in.
import { isLanguage, textIn } from ".";

const { lang } = document.documentElement;
export const language = isLanguage(lang) ? lang : "zh-CN";
export const text = textIn(language);
