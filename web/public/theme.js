// Runs before the page is drawn, so that it does not flash in the wrong colours.
// It is a file of its own because the site allows no inline scripts.
(() => {
	const root = document.documentElement;
	const theme = localStorage.getItem("theme");
	const systemIsDark = matchMedia("(prefers-color-scheme: dark)").matches;
	root.classList.toggle(
		"dark",
		theme === "dark" || (theme !== "light" && systemIsDark),
	);
	root.style.setProperty(
		"--hue",
		localStorage.getItem("hue") || root.dataset.hue,
	);
	// A multiple of 4 avoids blurry text.
	const offset = Math.floor((innerHeight * 30) / 100);
	root.style.setProperty(
		"--banner-height-extend",
		`${offset - (offset % 4)}px`,
	);
})();
