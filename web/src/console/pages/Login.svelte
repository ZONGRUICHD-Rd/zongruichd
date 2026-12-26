<script lang="ts">
import { authApi } from "@utils/api-client";
import { Notice } from "../notice.svelte";

let { onlogin }: { onlogin: () => Promise<void> } = $props();

const notice = new Notice();
let username = $state("");
let password = $state("");
let code = $state("");

function submit(event: SubmitEvent) {
	event.preventDefault();
	notice.run(async () => {
		const sent = { username: username.trim(), password, code: code.trim() };
		code = "";
		await authApi.login(sent);
		password = "";
		await onlogin();
	});
}
</script>

<form class="card-base max-w-md mx-4 md:mx-auto mt-[12vh] p-8 flex flex-col gap-4" onsubmit={submit}>
    <h1 class="title-mark !text-2xl before:!top-[0.6rem]">登录后台</h1>
    <label class="text-sm text-50">用户名
        <input class="field" bind:value={username} autocomplete="username" required>
    </label>
    <label class="text-sm text-50">密码
        <input class="field" type="password" bind:value={password} autocomplete="current-password" required>
    </label>
    <label class="text-sm text-50">验证码
        <input class="field" bind:value={code} inputmode="numeric" autocomplete="one-time-code" minlength="6" maxlength="16" required
               placeholder="身份验证器里的 6 位数，或一条恢复码">
    </label>
    {#if notice.text}<p role="alert" class="text-red-600 dark:text-red-400">{notice.text}</p>{/if}
    <button type="submit" class="button-solid" disabled={notice.busy}>{notice.busy ? "登录中…" : "登录"}</button>
    <a href="/" class="link self-center text-sm text-50">回到网站</a>
</form>
