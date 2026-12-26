import type { AstroIntegration } from "@swup/astro";

type TurnstileOptions = {
	sitekey: string;
	action?: string;
	theme?: "light" | "dark" | "auto";
	size?: "normal" | "compact" | "flexible";
	callback: (token: string) => void;
	"expired-callback"?: () => void;
	"error-callback"?: () => void;
};

declare global {
	interface Window {
		// type from '@swup/astro' is incorrect
		swup: AstroIntegration;
		turnstile?: {
			render: (target: HTMLElement, options: TurnstileOptions) => string;
			reset: (widgetId?: string) => void;
			remove: (widgetId?: string) => void;
		};
	}
}
