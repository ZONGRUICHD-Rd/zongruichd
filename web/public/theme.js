// Runs before the page is drawn, so that it does not flash in the wrong colours.
// It is a file of its own because the site allows no inline scripts.
(() => {
	const dark = matchMedia("(prefers-color-scheme: dark)");
	const apply = () => {
		const theme = localStorage.getItem("theme");
		document.documentElement.classList.toggle(
			"dark",
			theme === "dark" || (theme !== "light" && dark.matches),
		);
	};
	apply();
	dark.addEventListener("change", apply);
	addEventListener("zr:theme", apply);
})();
