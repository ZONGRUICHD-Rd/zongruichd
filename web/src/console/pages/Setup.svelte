<script lang="ts">
import { authApi } from "@utils/api-client";
import type { SetupInfo } from "@/types/api";
import { Notice } from "../notice.svelte";

const notice = new Notice();
let info = $state<SetupInfo | null>(null);
let password = $state("");
let again = $state("");
let done = $state(false);

// The token is in the fragment, so that it never reaches a server log. Take it
// out of the address bar and the history at once.
const token = location.hash.slice(1);
history.replaceState(null, "", location.pathname);

notice.run(async () => {
	if (!token) throw new Error("链接不完整，请在服务器上重新生成一条。");
	info = await authApi.setupStart(token);
});

function submit(event: SubmitEvent) {
	event.preventDefault();
	notice.run(async () => {
		if (password !== again) throw new Error("两次输入的密码不一致。");
		await authApi.setupFinish({ token, password });
		password = again = "";
		done = true;
	});
}
</script>

<div class="card-base max-w-lg mx-4 md:mx-auto my-[8vh] p-8">
    {#if done}
        <h1 class="title-mark !text-2xl mb-4">设置完成</h1>
        <p class="text-75">密码已保存，此链接随即失效。</p>
        <!-- A full page load: the session starts afresh. -->
        <a href="/console/" target="_self" class="button-solid mt-4">进入后台</a>
    {:else}
        <h1 class="title-mark !text-2xl mb-4">设置后台账号</h1>
        {#if info}
            <form class="flex flex-col gap-4" onsubmit={submit}>
                <label class="text-sm text-50">用户名
                    <input class="field" value={info.username} autocomplete="username" readonly>
                </label>
                <label class="text-sm text-50">密码，至少 12 个字符
                    <input class="field" type="password" bind:value={password} autocomplete="new-password" minlength="12" required>
                </label>
                <label class="text-sm text-50">再输一次密码
                    <input class="field" type="password" bind:value={again} autocomplete="new-password" required>
                </label>
                <button type="submit" class="button-solid" disabled={notice.busy}>{notice.busy ? "保存中…" : "完成设置"}</button>
            </form>
        {/if}
        {#if notice.text}<p role="alert" class="mt-4 text-[var(--danger)]">{notice.text}</p>{/if}
    {/if}
</div>
