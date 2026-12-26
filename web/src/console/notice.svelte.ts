/** Runs the actions of a page and holds what to tell about the last one. */
export class Notice {
	ok = $state(true);
	text = $state("");
	running = $state(0);

	get busy() {
		return this.running > 0;
	}

	/** Shows the text the task returns, or what went wrong. */
	async run(task: () => Promise<unknown>) {
		this.running++;
		this.text = "";
		try {
			const done = await task();
			this.say(typeof done === "string" ? done : "");
		} catch (error) {
			this.fail((error as Error).message);
		} finally {
			this.running--;
		}
	}

	say(text: string) {
		this.ok = true;
		this.text = text;
	}

	fail(text: string) {
		this.ok = false;
		this.text = text;
	}
}
