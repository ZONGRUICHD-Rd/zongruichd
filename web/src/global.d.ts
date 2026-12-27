type TurnstileOptions = {
	sitekey: string;
	action?: string;
	language?: string;
	theme?: "light" | "dark" | "auto";
	size?: "normal" | "compact" | "flexible";
	callback: (token: string) => void;
	"expired-callback"?: () => void;
	"error-callback"?: () => void;
};

declare global {
	interface Window {
		turnstile?: {
			render: (target: HTMLElement, options: TurnstileOptions) => string;
			reset: (widgetId?: string) => void;
			remove: (widgetId?: string) => void;
		};
	}
}

export {};
