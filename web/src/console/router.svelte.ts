/** The console is one page; this keeps its address bar and its view in step. */
class Router {
	path = $state(location.pathname);
	/** Changes on every visit, so that visiting a page again resets it. */
	visit = $state(0);
	/** Set while the current page holds changes that are not saved. */
	unsaved = false;

	private shown = location.href;

	constructor() {
		addEventListener("popstate", () => {
			if (this.mayLeave()) this.show();
			else history.pushState(null, "", this.shown);
		});
		addEventListener("beforeunload", (event) => {
			if (this.unsaved) event.preventDefault();
		});
	}

	go(path: string) {
		if (!this.mayLeave()) return;
		history.pushState(null, "", path);
		this.show();
		scrollTo(0, 0);
	}

	/** Changes the address without leaving the page. */
	rename(path: string) {
		history.replaceState(null, "", path);
		this.shown = location.href;
	}

	private show() {
		this.unsaved = false;
		this.shown = location.href;
		this.path = location.pathname;
		this.visit++;
	}

	private mayLeave() {
		return !this.unsaved || confirm("还有没保存的修改，确定离开吗？");
	}
}

export const router = new Router();
