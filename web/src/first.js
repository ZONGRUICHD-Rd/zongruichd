// Runs before the page is drawn. It is a file of its own because the site
// allows no inline scripts.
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
	// Another tab, or the page that had this one rendered in advance.
	addEventListener("storage", apply);
	document.addEventListener("prerenderingchange", apply);

	// The long lists of Chinese fonts. The first page does not wait for them;
	// later ones have them already, and show the right letters at once.
	const { fonts } = document.currentScript.dataset;
	const known = localStorage.getItem("fonts") === fonts;
	for (const href of fonts.split(" ")) {
		const link = document.createElement("link");
		link.rel = "stylesheet";
		link.href = href;
		if (known) link.blocking = "render";
		else link.onload = () => localStorage.setItem("fonts", fonts);
		document.head.append(link);
	}
})();
