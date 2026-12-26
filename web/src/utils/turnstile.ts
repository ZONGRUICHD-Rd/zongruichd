type Turnstile = NonNullable<Window["turnstile"]>;

let ready: Promise<Turnstile> | null = null;

/** Loads Cloudflare's script at most once. */
export function loadTurnstile(): Promise<Turnstile> {
	ready ??= new Promise((resolve, reject) => {
		const script = document.createElement("script");
		script.src =
			"https://challenges.cloudflare.com/turnstile/v0/api.js?render=explicit";
		script.async = true;
		script.onload = () => {
			if (window.turnstile) resolve(window.turnstile);
			else reject(new Error("turnstile"));
		};
		script.onerror = () => {
			ready = null;
			script.remove();
			reject(new Error("turnstile"));
		};
		document.head.append(script);
	});
	return ready;
}
